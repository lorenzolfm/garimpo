#[derive(Default)]
pub(super) struct FleetQueue {
    waits: Vec<f64>,
    delays: Vec<f64>,
    runs: std::collections::BTreeSet<database::types::RunId>,
    affected: std::collections::BTreeMap<database::types::ProjectSlug, database::types::ProjectId>,
    longest: Option<(f64, time::OffsetDateTime, database::types::RunId)>,
}

impl FleetQueue {
    pub(super) fn observe(
        &mut self,
        project: &database::queries::ci_projects::Project,
        jobs: &[database::queries::performance::PerformanceJob],
        since: time::OffsetDateTime,
    ) {
        self.delays.extend(crate::insights::suggest::holds::queue_delays(jobs, since));
        for (_, job, seconds) in crate::performance::compute_queue_wait_samples(jobs) {
            if job.created_at < since {
                continue;
            }
            self.waits.push(seconds);
            self.runs.insert(job.run_id);
            if seconds >= crate::insights::suggest::QUEUE_WAIT_P95_MIN_SECONDS {
                self.affected.insert(project.slug.clone(), project.id);
                if self.longest.is_none_or(|(max, _, _)| seconds > max)
                    && let Some(end) = job.started_at
                {
                    self.longest = Some((seconds, end, job.run_id));
                }
            }
        }
    }

    pub(super) fn run_count(&self) -> u32 {
        u32::try_from(self.runs.len()).unwrap_or(u32::MAX)
    }

    pub(super) async fn occupancy(
        &self,
        connection: &mut database::ReadConnection<'_>,
    ) -> Result<String, database::Error> {
        let Some((seconds, end, run)) = self.longest else {
            return Ok("Worker lease timings are missing.".to_owned());
        };
        let start = end - time::Duration::seconds_f64(seconds);
        let occupants =
            database::queries::performance::list_slot_occupants(connection, start, end).await?;
        if occupants.is_empty() {
            return Ok(format!(
                "No worker job overlaps were recorded during the longest wait (run #{}).",
                *run
            ));
        }
        let jobs = occupants
            .iter()
            .map(|slot| {
                let finish = slot.slice.finished_at.unwrap_or(end).min(end);
                let duration = finish - slot.slice.started_at.max(start);
                format!(
                    "{}/{} #{} ({})",
                    slot.project.as_str(),
                    slot.name.as_str(),
                    *slot.run_id,
                    crate::insights::suggest::format_duration_brief(duration.as_seconds_f64())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        Ok(format!("Jobs occupying slots during the longest wait (run #{}): {jobs}.", *run))
    }

    pub(super) fn suggestion(
        &self,
        online: &[database::queries::performance::OnlineCapacity],
        days: crate::insights::BaselineDays,
        end: time::OffsetDateTime,
        cause: &str,
    ) -> Option<(database::types::ProjectId, crate::insights::suggest::SuggestedInsight)> {
        let p95 = crate::performance::percentile(&self.waits, 0.95)?;
        if p95 < crate::insights::suggest::QUEUE_WAIT_P95_MIN_SECONDS {
            return None;
        }
        let runs = self.run_count();
        let total_delay = self.delays.iter().sum();
        let rank_score = crate::insights::suggest::weekly_rank(runs, total_delay, days)?;
        let owner = *self.affected.values().min()?;
        let projects = self.affected.iter().map(|(slug, id)| (*id, slug.clone())).collect();
        let slots: i32 = online.iter().map(|worker| i32::from(worker.max_concurrency.get())).sum();
        let blocked: i32 = online
            .iter()
            .filter_map(|worker| worker.blocked_ci_slots)
            .map(|count| i32::from(*count))
            .sum();
        let capacity = format!(
            "{} online workers have {slots} slots configured, with {blocked} blocked for CI.",
            online.len()
        );
        let summary = format!(
            "Jobs waited {} at p95 across {runs} runs from {}.",
            crate::insights::suggest::format_duration_brief(p95),
            crate::insights::suggest::recheck::recent_period(end, days)
        );
        let metric = database::types::insights::InsightMetric::QueueWaitP95;
        let mut details = Vec::new();
        for worker in online.iter().take(5) {
            details.push(format!(
                "{} has {} slots",
                worker.name.as_str(),
                worker.max_concurrency.get()
            ));
        }
        details.push(format!(
            "Waiting made {} of {} finished runs end later, by {} in total and a median of {}.",
            self.delays.iter().filter(|seconds| **seconds > 0.0).count(),
            self.delays.len(),
            crate::insights::suggest::format_duration_brief(total_delay),
            crate::insights::suggest::format_duration_brief(crate::performance::percentile(
                &self.delays,
                0.5
            )?)
        ));
        details.push(format!("{} jobs sampled after dependencies completed.", self.waits.len()));
        let suggestion = crate::insights::suggest::SuggestedInsight {
            signal_kind: database::types::insights::InsightSignalKind::Ci,
            fingerprint: database::types::insights::InsightFingerprint::parse(
                database::queries::insights::FLEET_QUEUE.to_owned(),
            )
            .ok()?,
            target: database::types::insights::InsightTarget::try_new(
                metric,
                database::types::insights::InsightScope::Project,
            )
            .ok()?,
            title: crate::insights::suggest::make_title("Fleet CI queue wait"),
            summary: crate::insights::suggest::make_summary(&format!(
                "{} projects had jobs waiting at least 1 min. {capacity}",
                self.affected.len()
            )),
            action: crate::insights::suggest::make_action(cause),
            evidence: crate::insights::suggest::make_evidence(
                &summary,
                Some("queue_wait_p95"),
                None,
                Some("/machines"),
                Some("View machines"),
                runs,
                details,
            )
            .with_affected_projects(projects)
            .unwrap_or_else(|_| unreachable!("bounded by project sweep limit")),
            options: crate::insights::suggest::make_options(vec![
                crate::insights::suggest::make_option(
                    "Compare the longest wait with worker lease history",
                    "Checks whether occupied slots explain the delay before changing capacity.",
                    database::types::insights::OptionEffort::Low,
                    true,
                ),
                crate::insights::suggest::make_option(
                    "Record available slots and matching labels at dispatch",
                    "Distinguishes full workers from jobs without an eligible worker.",
                    database::types::insights::OptionEffort::Medium,
                    false,
                ),
            ]),
            expected_impact: crate::insights::suggest::weekly_impact(rank_score),
            confidence: crate::insights::suggest::make_confidence(
                0.65 + f64::from(runs.min(30)) * 0.01,
            ),
            rank_score,
            baseline_value: database::types::insights::MetricValue::try_new(metric, p95).ok()?,
            baseline_days: days,
            baseline_sample_count: crate::insights::suggest::make_sample_count(runs),
        };
        Some((owner, suggestion))
    }
}

#[cfg(test)]
mod tests {
    use super::FleetQueue;

    #[test]
    fn fleet_queue_suggestion_links_to_machines() {
        let mut fleet = FleetQueue::default();
        for run in 1..=5 {
            fleet.waits.push(180.0);
            fleet.delays.push(180.0);
            fleet.runs.insert(database::types::RunId::try_from(run).unwrap());
        }
        fleet.affected.insert(
            database::types::ProjectSlug::try_from("alpha").unwrap(),
            database::types::ProjectId::try_from(1).unwrap(),
        );
        fleet.affected.insert(
            database::types::ProjectSlug::try_from("beta").unwrap(),
            database::types::ProjectId::try_from(2).unwrap(),
        );
        let online = vec![database::queries::performance::OnlineCapacity {
            name: database::types::WorkerName::try_from("worker-ci-01").unwrap(),
            max_concurrency: database::types::ci::MaxConcurrency::try_new(2).unwrap(),
            blocked_ci_slots: Some(database::types::PositiveSmallint::try_from(1).unwrap()),
        }];
        let days = crate::insights::BaselineDays::try_new(7).unwrap();
        let (owner, suggestion) = fleet
            .suggestion(&online, days, time::OffsetDateTime::UNIX_EPOCH, "Jobs occupying slots.")
            .expect("fleet suggestion should be emitted");
        assert_eq!(owner, database::types::ProjectId::try_from(1).unwrap());
        assert_eq!(suggestion.evidence.link(), Some("/machines"));
        assert_eq!(suggestion.evidence.link_label(), Some("View machines"));
    }
}
