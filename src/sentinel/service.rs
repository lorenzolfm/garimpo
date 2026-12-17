const MODEL_CONCURRENCY_MAX: usize = 4;
const SWEEP_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(2);

const _: () = assert!(MODEL_CONCURRENCY_MAX > 0);
const _: () = assert!(!SWEEP_TIMEOUT.is_zero());

pub struct SentinelRuntime {
    config: std::sync::Arc<sentinel::config::Config>,
    grafana: crate::sentinel::grafana::Grafana,
    github: crate::sentinel::github::GitHub,
    login: Option<String>,
    mcp: Option<crate::sentinel::mcp::Mcp>,
    model: Option<crate::sentinel::model::Model>,
    model_budget: tokio::sync::Mutex<sentinel::explain::CallBudget>,
    sweep_lock: tokio::sync::Mutex<()>,
}

impl SentinelRuntime {
    #[must_use]
    pub fn new(
        config: std::sync::Arc<sentinel::config::Config>,
        grafana: crate::sentinel::grafana::Grafana,
        github: crate::sentinel::github::GitHub,
        login: Option<String>,
        mcp: Option<crate::sentinel::mcp::Mcp>,
        model: Option<crate::sentinel::model::Model>,
    ) -> Self {
        let limit = config.policy().max_model_calls_per_day();
        Self {
            config,
            grafana,
            github,
            login,
            mcp,
            model,
            model_budget: tokio::sync::Mutex::new(sentinel::explain::CallBudget::new(limit)),
            sweep_lock: tokio::sync::Mutex::new(()),
        }
    }

    #[must_use]
    pub fn config(&self) -> std::sync::Arc<sentinel::config::Config> {
        std::sync::Arc::clone(&self.config)
    }

    #[must_use]
    pub const fn github(&self) -> &crate::sentinel::github::GitHub {
        &self.github
    }

    pub async fn run_sweep(
        &self,
        pool: &database::Pool,
    ) -> Result<features::sentinel::SweepSummary, features::sentinel::SweepError> {
        let Ok(sweep_guard) = self.sweep_lock.try_lock() else {
            return Err(features::sentinel::SweepError::AlreadyRunning);
        };
        let result = match tokio::time::timeout(SWEEP_TIMEOUT, self.run_sweep_locked(pool)).await {
            Ok(outcome) => outcome,
            Err(_) => Err(features::sentinel::SweepError::TimedOut),
        };
        drop(sweep_guard);
        result
    }

    async fn run_sweep_locked(
        &self,
        pool: &database::Pool,
    ) -> Result<features::sentinel::SweepSummary, features::sentinel::SweepError> {
        let (now, tracked) = features::sentinel::load_tracked_findings(pool)
            .await
            .map_err(features::sentinel::SweepError::Database)?;

        let login = self.login.as_deref();
        let tests = features::sentinel::signals::load(pool, &self.config, true)
            .await
            .map_err(features::sentinel::SweepError::Ledger)?;
        let (mut observed, project_observed, ledger_result) = tokio::join!(
            crate::sentinel::sweep::observe(&self.config, &self.grafana, now),
            crate::sentinel::sweep::observe_project_probes(
                tests.project_probes,
                &self.grafana,
                now,
            ),
            crate::sentinel::sweep::fetch_ledger(&self.config, &self.github, login, tests.repos),
        );
        observed.findings.extend(project_observed.findings);
        observed.failures.extend(project_observed.failures);
        observed.findings.extend(tests.findings);
        observed.failures.extend(tests.failures);
        let (_, repo_ledgers) = ledger_result
            .map_err(|error| features::sentinel::SweepError::Ledger(error.to_string()))?;

        let findings_observed = u32::try_from(observed.findings.len()).unwrap_or(u32::MAX);
        let probe_failures = u32::try_from(observed.failures.len()).unwrap_or(u32::MAX);
        let failed_probes = observed.failures.into_iter().map(|(probe, _)| probe).collect();
        let input = self
            .prepare_plan(
                now,
                &observed.findings,
                &tracked,
                repo_ledgers,
                features::sentinel::Coverage::Sweep { failed_probes, started_at: now },
            )
            .await;
        let features::sentinel::CommittedPlan { actions, tally } = pool
            .write(async move |connection| {
                features::sentinel::commit_plan(connection, &input).await
            })
            .await
            .map_err(features::sentinel::SweepError::Database)?;
        Ok(features::sentinel::SweepSummary { findings_observed, probe_failures, tally, actions })
    }

    pub(crate) async fn prepare_notification(
        &self,
        pool: &database::Pool,
        notification: features::sentinel::webhook::TriageNotification,
    ) -> Result<Option<features::sentinel::CommitSweepInput>, crate::outbox::Error> {
        let refresh = notification.findings_to_refresh();
        let observed_at = pool.now().get();
        let current = if refresh.is_empty() {
            std::collections::BTreeMap::new()
        } else {
            let alerts = self.grafana.alerts().await?;
            sentinel::detect::active_alerts_for(&self.config, &alerts, &refresh, observed_at)
        };
        let features::sentinel::webhook::NotificationFindings { active, tracked, confirmed } =
            features::sentinel::webhook::load(pool, notification, current, observed_at).await?;
        if tracked.is_empty() {
            return Ok(None);
        }
        let tests = features::sentinel::signals::load(pool, &self.config, false).await?;
        let ledger_started_at = pool.now().get();
        let (_, ledger) = crate::sentinel::sweep::fetch_ledger(
            &self.config,
            &self.github,
            self.login.as_deref(),
            tests.repos,
        )
        .await?;
        Ok(Some(
            self.prepare_plan(
                ledger_started_at,
                &active,
                &tracked,
                ledger,
                features::sentinel::Coverage::Notification(confirmed),
            )
            .await,
        ))
    }

    async fn prepare_plan(
        &self,
        now: time::OffsetDateTime,
        findings: &[sentinel::finding::Finding],
        tracked: &[sentinel::triage::TrackedFinding],
        repo_ledgers: Vec<crate::sentinel::sweep::RepoLedger>,
        coverage: features::sentinel::Coverage,
    ) -> features::sentinel::CommitSweepInput {
        let ledger: Vec<_> = repo_ledgers.into_iter().flat_map(|repo| repo.entries).collect();
        let failed_probes: &[_] = match &coverage {
            features::sentinel::Coverage::Sweep { failed_probes, .. } => failed_probes,
            features::sentinel::Coverage::Notification(_) => &[],
        };
        let plan = sentinel::triage::plan_with_history(
            findings,
            tracked,
            failed_probes,
            &ledger,
            &self.config,
            now,
        );
        let best_ledger = sentinel::ledger::index_best(&ledger);

        let explanations = match &coverage {
            features::sentinel::Coverage::Sweep { .. } => self.explain_writes(&plan, now).await,
            features::sentinel::Coverage::Notification(_) => Vec::new(),
        };

        let mut active_items = Vec::with_capacity(plan.items().len());
        let mut explanation_iter = explanations.into_iter();
        for item in plan.items() {
            let decision = match &item.decision {
                sentinel::triage::Decision::Open { route } => {
                    let explanation = explanation_iter.next().flatten();
                    let evidence = self.config.evidence_for_repo(route.repo);
                    let context = sentinel::render::Context {
                        grafana_url: self.config.policy().grafana_url(),
                        evidence,
                        now,
                    };
                    let draft = sentinel::render::issue_with_explanation(
                        item.finding,
                        *route,
                        context,
                        explanation.as_ref(),
                    );
                    features::sentinel::PlannedActiveDecision::Open {
                        payload: features::sentinel::SentinelWritePayload::Open {
                            repo: route.repo.to_string(),
                            title: draft.title,
                            body: draft.body,
                            labels: draft.labels,
                        },
                    }
                },
                sentinel::triage::Decision::Comment { entry, .. } => {
                    let explanation = explanation_iter.next().flatten();
                    let evidence = self.config.evidence_for_repo(entry.repo());
                    let context = sentinel::render::Context {
                        grafana_url: self.config.policy().grafana_url(),
                        evidence,
                        now,
                    };
                    let body = sentinel::render::recurrence_comment_with_explanation(
                        item.finding,
                        context,
                        explanation.as_ref(),
                    );
                    features::sentinel::PlannedActiveDecision::Comment {
                        entry: (*entry).clone(),
                        payload: features::sentinel::SentinelWritePayload::Comment {
                            repo: entry.repo().to_string(),
                            number: entry.number(),
                            body,
                        },
                    }
                },
                sentinel::triage::Decision::Reopen { entry, .. } => {
                    let explanation = explanation_iter.next().flatten();
                    let evidence = self.config.evidence_for_repo(entry.repo());
                    let context = sentinel::render::Context {
                        grafana_url: self.config.policy().grafana_url(),
                        evidence,
                        now,
                    };
                    let body = sentinel::render::regression_comment_with_explanation(
                        item.finding,
                        context,
                        explanation.as_ref(),
                    );
                    features::sentinel::PlannedActiveDecision::Reopen {
                        entry: (*entry).clone(),
                        payload: features::sentinel::SentinelWritePayload::Reopen {
                            repo: entry.repo().to_string(),
                            number: entry.number(),
                            body,
                        },
                    }
                },
                sentinel::triage::Decision::Keep { entry } => {
                    features::sentinel::PlannedActiveDecision::Keep { entry: (*entry).clone() }
                },
                sentinel::triage::Decision::Held(hold) => {
                    let entry = best_ledger.get(&item.finding.fingerprint()).copied().cloned();
                    features::sentinel::PlannedActiveDecision::Held { hold: hold.clone(), entry }
                },
            };
            active_items.push(features::sentinel::PlannedActiveItem {
                finding: item.finding.clone(),
                decision,
            });
        }
        assert!(explanation_iter.next().is_none());

        let mut quiet_items = Vec::with_capacity(plan.quiet_items().len());
        for quiet in plan.quiet_items() {
            let decision = match &quiet.decision {
                sentinel::triage::QuietDecision::Quiet { entry, close } => {
                    let body = sentinel::render::quiet_comment(
                        quiet.tracked.fingerprint,
                        quiet.tracked.last_seen,
                        *close,
                        now,
                    );
                    features::sentinel::PlannedQuietDecision::Quiet {
                        entry: Box::new((*entry).clone()),
                        payload: Box::new(features::sentinel::SentinelWritePayload::Quiet {
                            repo: entry.repo().to_string(),
                            number: entry.number(),
                            body,
                            close: *close,
                        }),
                    }
                },
                sentinel::triage::QuietDecision::Held(hold) => {
                    features::sentinel::PlannedQuietDecision::Held { hold: hold.clone() }
                },
            };
            quiet_items.push(features::sentinel::PlannedQuietItem {
                fingerprint: quiet.tracked.fingerprint,
                last_seen: quiet.tracked.last_seen,
                decision,
            });
        }

        features::sentinel::CommitSweepInput {
            ledger,
            active_items,
            quiet_items,
            coverage,
            ledger_started_at: now,
            max_opened_per_day: self.config.policy().max_opened_per_day(),
        }
    }

    async fn explain_writes(
        &self,
        plan: &sentinel::triage::Plan<'_>,
        now: time::OffsetDateTime,
    ) -> Vec<Option<sentinel::explain::Explanation>> {
        let write_items: Vec<(&sentinel::finding::Finding, sentinel::explain::PlannedAction)> =
            plan.items()
                .iter()
                .filter_map(|item| {
                    let action = match item.decision {
                        sentinel::triage::Decision::Open { .. } => {
                            sentinel::explain::PlannedAction::Open
                        },
                        sentinel::triage::Decision::Comment { .. } => {
                            sentinel::explain::PlannedAction::Comment
                        },
                        sentinel::triage::Decision::Reopen { .. } => {
                            sentinel::explain::PlannedAction::Reopen
                        },
                        sentinel::triage::Decision::Keep { .. }
                        | sentinel::triage::Decision::Held(_) => return None,
                    };
                    Some((item.finding, action))
                })
                .collect();
        let Some(model) = self.model.as_ref() else {
            return vec![None; write_items.len()];
        };
        if write_items.is_empty() {
            return Vec::new();
        }
        let can_call = {
            let mut budget = self.model_budget.lock().await;
            budget.clamp_limit(self.config.policy().max_model_calls_per_day());
            budget.can_call(now)
        };
        let mcp_context = if can_call {
            if let Some(mcp) = self.mcp.as_ref() {
                let (gathered, warnings) = mcp.gather_context().await;
                for warning in warnings {
                    tracing::warn!(%warning, "sentinel MCP context warning");
                }
                gathered
            } else {
                sentinel::explain::McpContext::default()
            }
        } else {
            return vec![None; write_items.len()];
        };

        let mut packets = Vec::new();
        let mut slots = Vec::with_capacity(write_items.len());
        {
            let mut budget = self.model_budget.lock().await;
            for (finding, action) in write_items {
                if budget.try_reserve(now) {
                    packets.push(sentinel::explain::EvidencePacket::build(
                        finding,
                        action,
                        self.config.policy().grafana_url(),
                        self.config.policy().garimpo_url(),
                        now,
                        &mcp_context,
                    ));
                    slots.push(true);
                } else {
                    slots.push(false);
                }
            }
        }
        let allowed_hosts =
            std::sync::Arc::new(sentinel::explain::AllowedHosts::from_policy(self.config.policy()));
        let outcomes =
            crate::sentinel::sweep::run_bounded(packets, MODEL_CONCURRENCY_MAX, |packet| {
                let model = model.clone();
                let hosts = std::sync::Arc::clone(&allowed_hosts);
                async move { model.explain(&packet, &hosts).await }
            })
            .await;
        let mut outcomes_iter = outcomes.into_iter();
        let mut results = Vec::with_capacity(slots.len());
        for queued in slots {
            if !queued {
                results.push(None);
                continue;
            }
            match outcomes_iter.next() {
                Some(Ok(explanation)) => results.push(Some(explanation)),
                Some(Err(error)) => {
                    tracing::warn!(%error, "sentinel AI triage unavailable; using plain body");
                    results.push(None);
                },
                None => unreachable!("each queued model job produced an outcome"),
            }
        }
        results
    }
}

impl features::sentinel::SweepRunner for SentinelRuntime {
    fn sweep_now<'a>(
        &'a self,
        pool: &'a database::Pool,
    ) -> std::pin::Pin<
        Box<
            dyn Future<
                    Output = Result<
                        features::sentinel::SweepSummary,
                        features::sentinel::SweepError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(self.run_sweep(pool))
    }
}
