const SETTLED: time::Duration = time::Duration::DAY;

struct Wait {
    project_id: database::types::ProjectId,
    run_id: database::types::RunId,
    created_at: time::OffsetDateTime,
    started_at: Option<time::OffsetDateTime>,
    seconds: f64,
}

#[derive(Default)]
pub(super) struct FleetQueue {
    waits: Vec<Wait>,
    delays: Vec<crate::insights::suggest::shifts::Sample>,
    projects: std::collections::BTreeMap<database::types::ProjectId, database::types::ProjectSlug>,
}

impl Wait {
    fn is_long(&self) -> bool {
        self.seconds >= crate::insights::suggest::QUEUE_WAIT_P95_MIN_SECONDS
    }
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
            self.projects.entry(project.id).or_insert_with(|| project.slug.clone());
            self.waits.push(Wait {
                project_id: project.id,
                run_id: job.run_id,
                created_at: job.created_at,
                started_at: job.started_at,
                seconds,
            });
        }
    }

    fn shift(&self) -> Option<crate::insights::suggest::shifts::Shift> {
        crate::insights::suggest::shifts::Shift::latest(self.delays.clone(), SETTLED)
    }

    fn waits_since(&self, since: Option<time::OffsetDateTime>) -> impl Iterator<Item = &Wait> {
        self.waits.iter().filter(move |wait| since.is_none_or(|since| wait.created_at >= since))
    }

    pub(super) fn run_count(&self) -> u32 {
        count_runs(self.waits.iter())
    }

    pub(super) async fn occupancy(
        &self,
        connection: &mut database::ReadConnection<'_>,
    ) -> Result<String, database::Error> {
        let since = self.shift().map(|shift| shift.since);
        let longest = self
            .waits_since(since)
            .filter(|wait| wait.is_long())
            .filter_map(|wait| Some((wait.seconds, wait.started_at?, wait.run_id)))
            .max_by(|(left, ..), (right, ..)| left.total_cmp(right));
        let Some((seconds, end, run)) = longest else {
            return Ok("garimpo has no record of when a worker took these jobs.".to_owned());
        };
        let start = end - time::Duration::seconds_f64(seconds);
        let occupants =
            database::queries::performance::list_slot_occupants(connection, start, end).await?;
        if occupants.is_empty() {
            return Ok(format!(
                "garimpo recorded no other job on the workers during the longest wait (run #{}).",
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
                    crate::insights::wording::duration(duration.as_seconds_f64())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        Ok(format!("These jobs held the workers during the longest wait (run #{}): {jobs}.", *run))
    }

    pub(super) fn suggestion(
        &self,
        online: &[database::queries::performance::OnlineCapacity],
        days: crate::insights::BaselineDays,
        end: time::OffsetDateTime,
        cause: &str,
    ) -> Option<(database::types::ProjectId, crate::insights::suggest::SuggestedInsight)> {
        let shift = self.shift();
        let since = shift.map(|shift| shift.since);
        let waits: Vec<f64> = self.waits_since(since).map(|wait| wait.seconds).collect();
        let delays: Vec<f64> = self
            .delays
            .iter()
            .filter(|(created_at, _)| since.is_none_or(|since| *created_at >= since))
            .map(|(_, seconds)| *seconds)
            .collect();
        let p95 = crate::performance::percentile(&waits, 0.95)?;
        if p95 < crate::insights::suggest::QUEUE_WAIT_P95_MIN_SECONDS {
            return None;
        }
        let runs = count_runs(self.waits_since(since));
        let total_delay: f64 = delays.iter().sum();
        let share = crate::insights::suggest::shifts::as_f64(self.delays.len())
            / crate::insights::suggest::shifts::as_f64(delays.len().max(1));
        assert!(share >= 1.0 || delays.is_empty());
        let rank_score = crate::insights::suggest::weekly_rank(runs, total_delay * share, days)?;
        let affected: std::collections::BTreeMap<_, _> = self
            .waits_since(since)
            .filter(|wait| wait.is_long())
            .filter_map(|wait| Some((self.projects.get(&wait.project_id)?, wait.project_id)))
            .collect();
        let owner = *affected.values().min()?;
        let projects = affected.iter().map(|(slug, id)| (*id, (*slug).clone())).collect();
        let slots: i32 = online.iter().map(|worker| i32::from(worker.max_concurrency.get())).sum();
        let blocked: i32 = online
            .iter()
            .filter_map(|worker| worker.blocked_ci_slots)
            .map(|count| i32::from(*count))
            .sum();
        let longest = crate::insights::wording::duration(p95);
        let capacity = format!(
            "The fleet has {} online with {slots} job slots, and {blocked} of those can't take \
             CI jobs now.",
            crate::insights::wording::plural(
                crate::insights::suggest::fuzzing::count(online.len()),
                "worker",
                "workers"
            )
        );
        let summary = format!(
            "1 job in 20 waited {longest} or more for a worker, over {runs} runs from {}.",
            since.map_or_else(
                || crate::insights::suggest::recheck::recent_period(end, days),
                |since| crate::insights::suggest::recheck::period_between(since, end)
            )
        );
        let metric = database::types::insights::InsightMetric::QueueWaitP95;
        let mut details: Vec<String> =
            shift.iter().map(|shift| shift.describe("The delay of a typical run")).collect();
        for worker in online.iter().take(5) {
            details.push(format!(
                "{} has {} slots",
                worker.name.as_str(),
                worker.max_concurrency.get()
            ));
        }
        details.push(format!(
            "Waiting made {} of {} finished runs end later, by {} in total and {} in a typical \
             run.",
            delays.iter().filter(|seconds| **seconds > 0.0).count(),
            delays.len(),
            crate::insights::wording::duration(total_delay),
            crate::insights::wording::duration(crate::performance::percentile(&delays, 0.5)?)
        ));
        details.push(format!(
            "garimpo measured {} jobs, each from the moment when it could start.",
            waits.len()
        ));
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
            title: crate::insights::suggest::make_title(
                &crate::insights::wording::fleet_queue_title(p95),
            ),
            summary: crate::insights::suggest::make_summary(&format!(
                "1 CI job in 20 waits {longest} or more before a worker starts it. Jobs of {} \
                 waited at least a minute. {capacity}",
                crate::insights::wording::plural(
                    crate::insights::suggest::fuzzing::count(affected.len()),
                    "project",
                    "projects"
                )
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
                    "Check what held the workers during the longest wait",
                    "If one long job held a slot, make it shorter or run it when nobody waits. \
                     Looking costs nothing and changes nothing.",
                    [
                        crate::insights::suggest::HIGH,
                        crate::insights::suggest::LOW,
                        crate::insights::suggest::LOW,
                    ],
                    true,
                ),
                crate::insights::suggest::make_option(
                    "Add a job slot to a worker that has memory left",
                    "More jobs of the fleet then run at the same time. Jobs on one machine share \
                     its memory and CPU, so each of them can get slower.",
                    [
                        crate::insights::suggest::HIGH,
                        crate::insights::suggest::MEDIUM,
                        crate::insights::suggest::MEDIUM,
                    ],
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
            baseline_since: since,
            baseline_sample_count: crate::insights::suggest::make_sample_count(runs),
        };
        Some((owner, suggestion))
    }
}

fn count_runs<'wait>(waits: impl Iterator<Item = &'wait Wait>) -> u32 {
    let runs: std::collections::BTreeSet<_> = waits.map(|wait| wait.run_id).collect();
    u32::try_from(runs.len()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    fn fleet(hourly_waits: &[f64]) -> super::FleetQueue {
        let mut fleet = super::FleetQueue::default();
        for (run, seconds) in (1_i64..).zip(hourly_waits) {
            let created_at = time::OffsetDateTime::UNIX_EPOCH + time::Duration::hours(run * 3);
            fleet.waits.push(super::Wait {
                project_id: database::types::ProjectId::try_from(1 + run % 2).unwrap(),
                run_id: database::types::RunId::try_from(run).unwrap(),
                created_at,
                started_at: Some(created_at + time::Duration::seconds_f64(*seconds)),
                seconds: *seconds,
            });
            fleet.delays.push((created_at, *seconds));
        }
        for (id, slug) in [(1, "alpha"), (2, "beta")] {
            fleet.projects.insert(
                database::types::ProjectId::try_from(id).unwrap(),
                database::types::ProjectSlug::try_from(slug).unwrap(),
            );
        }
        fleet
    }

    fn suggest(
        fleet: &super::FleetQueue,
    ) -> Option<(database::types::ProjectId, crate::insights::suggest::SuggestedInsight)> {
        let online = vec![database::queries::performance::OnlineCapacity {
            name: database::types::WorkerName::try_from("worker-ci-01").unwrap(),
            max_concurrency: database::types::ci::MaxConcurrency::try_new(2).unwrap(),
            blocked_ci_slots: Some(database::types::PositiveSmallint::try_from(1).unwrap()),
        }];
        let days = crate::insights::BaselineDays::try_new(7).unwrap();
        let end = time::OffsetDateTime::UNIX_EPOCH + time::Duration::WEEK;
        fleet.suggestion(&online, days, end, "Jobs occupying slots.")
    }

    #[test]
    fn queue_waits_are_estimated_from_the_runs_since_they_changed() {
        let runs = |earlier: f64, recent: f64, count: usize| {
            let mut waits = vec![earlier; 20];
            waits.extend(std::iter::repeat_n(recent, count));
            fleet(&waits)
        };
        assert!(suggest(&runs(600.0, 5.0, 12)).is_none());
        let (_, burst) = suggest(&runs(600.0, 5.0, 3)).unwrap();
        assert_eq!(burst.baseline_since, None);
        let (_, slower) = suggest(&runs(5.0, 600.0, 12)).unwrap();
        assert!((slower.rank_score.get() - 32.0 * 600.0 / 60.0).abs() < 1e-9);
        assert_eq!(*slower.baseline_sample_count, 12);
        let details = slower.evidence.details();
        assert!(details[0].contains("from 5 s to 10 min on 1970-01-03"), "{details:?}");
    }

    #[test]
    fn a_queue_change_younger_than_a_day_is_not_a_change_yet() {
        let mut waits = vec![600.0; 20];
        waits.extend([5.0; 8]);
        let mut fleet = fleet(&waits);
        let start = fleet.delays[19].0;
        for (minutes, (created_at, _)) in (1_i64..).zip(&mut fleet.delays[20..]) {
            *created_at = start + time::Duration::minutes(minutes);
        }
        assert_eq!(fleet.shift(), None);
        fleet.delays[27].0 = start + time::Duration::days(2);
        assert_eq!(fleet.shift().unwrap().since, start + time::Duration::minutes(1));
    }

    #[test]
    fn fleet_queue_suggestion_links_to_machines() {
        let (owner, suggestion) = suggest(&fleet(&[180.0; 5])).unwrap();
        crate::insights::suggest::reading_tests::assert_card_reads_well(
            &suggestion,
            "CI jobs",
            "fleet",
            "CI jobs of the fleet can wait 3 min for workers",
        );
        assert_eq!(owner, database::types::ProjectId::try_from(1).unwrap());
        assert_eq!(suggestion.evidence.link(), Some("/machines"));
        assert_eq!(suggestion.evidence.link_label(), Some("View machines"));
    }
}
