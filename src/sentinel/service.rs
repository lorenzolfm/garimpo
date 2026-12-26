const MODEL_CONCURRENCY_MAX: usize = 4;
pub const SWEEP_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(4);

const _: () = assert!(MODEL_CONCURRENCY_MAX > 0);
const _: () = assert!(SWEEP_TIMEOUT.as_secs() >= 2 * crate::sentinel::model::TIMEOUT.as_secs());

pub struct SentinelRuntime {
    configured: Option<Configured>,
    connector: std::sync::Arc<crate::data_sources::GrafanaConnector>,
    cipher: std::sync::Arc<seal::Cipher>,
    sweep_lock: tokio::sync::Mutex<()>,
}

pub struct Configured {
    config: std::sync::Arc<sentinel::config::Config>,
    grafana: crate::sentinel::grafana::Grafana,
    github: crate::sentinel::github::GitHub,
    login: Option<String>,
    mcp: Option<crate::sentinel::mcp::Mcp>,
    model: Option<crate::sentinel::model::Model>,
    model_budget: tokio::sync::Mutex<sentinel::explain::CallBudget>,
}

impl Configured {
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

    pub(crate) async fn prepare_notification(
        &self,
        pool: &database::Pool,
        notification: features::sentinel::webhook::TriageNotification,
    ) -> Result<Option<features::sentinel::CommitSweepInput>, crate::outbox::Error> {
        let features::sentinel::learning::Standing { paused, changes } =
            features::sentinel::learning::standing(pool).await?;
        if paused {
            return Ok(None);
        }
        let planner = self.planner(&changes);
        let refresh = notification.findings_to_refresh();
        let observed_at = pool.now().get();
        let current = if refresh.is_empty() {
            std::collections::BTreeMap::new()
        } else {
            let alerts = self.grafana.alerts().await?;
            sentinel::detect::active_alerts_for(&planner.config, &alerts, &refresh, observed_at)
        };
        let features::sentinel::webhook::NotificationFindings {
            mut active,
            tracked,
            suggested,
            confirmed,
        } = features::sentinel::webhook::load(pool, notification, current, observed_at).await?;
        if tracked.is_empty() {
            return Ok(None);
        }
        active.retain(|finding| planner.config.alert_is_old_enough(finding, observed_at));
        sentinel::learn::adjust(&mut active, &changes);
        let tests = features::sentinel::signals::load(
            pool,
            Some(&self.config),
            features::sentinel::signals::Scope::Repositories,
        )
        .await?;
        let ledger_started_at = pool.now().get();
        let (_, ledger) = crate::sentinel::sweep::fetch_ledger(
            &self.config,
            &self.github,
            self.login.as_deref(),
            tests.repos,
        )
        .await?;
        Ok(Some(
            planner
                .prepare_plan(
                    ledger_started_at,
                    &active,
                    sentinel::triage::History {
                        tracked: &tracked,
                        suggested: &suggested,
                        unswept_probes: &[],
                    },
                    &tests.visibilities,
                    ledger,
                    features::sentinel::Coverage::Notification(confirmed),
                )
                .await,
        ))
    }

    fn planner(&self, changes: &[sentinel::learn::Change]) -> Planner<'_> {
        Planner { configured: self, config: std::sync::Arc::new(self.config.with_changes(changes)) }
    }
}

struct Planner<'c> {
    configured: &'c Configured,
    config: std::sync::Arc<sentinel::config::Config>,
}

impl Planner<'_> {
    async fn prepare_plan(
        &self,
        now: time::OffsetDateTime,
        findings: &[sentinel::finding::Finding],
        history: sentinel::triage::History<'_>,
        visibilities: &features::sentinel::suggestions::Visibilities,
        repo_ledgers: Vec<crate::sentinel::sweep::RepoLedger>,
        coverage: features::sentinel::Coverage,
    ) -> features::sentinel::CommitSweepInput {
        let ledger: Vec<_> = repo_ledgers.into_iter().flat_map(|repo| repo.entries).collect();
        let plan =
            sentinel::triage::plan_with_history(findings, history, &ledger, &self.config, now);
        let best_ledger = sentinel::ledger::index_best(&ledger);

        let explanations = match &coverage {
            features::sentinel::Coverage::Sweep { .. } => {
                self.explain_new_suggestions(&plan, visibilities, now).await
            },
            features::sentinel::Coverage::Notification(_) => vec![None; plan.items().len()],
        };
        assert_eq!(explanations.len(), plan.items().len());
        let context = |finding: &sentinel::finding::Finding, repo: &sentinel::config::Repo| {
            features::sentinel::suggestions::render_context(
                &self.config,
                finding,
                repo,
                visibilities,
                now,
            )
        };

        let mut active_items = Vec::with_capacity(plan.items().len());
        for (item, explanation) in plan.items().iter().zip(explanations) {
            let decision = match &item.decision {
                sentinel::triage::Decision::Open { route } => {
                    let context = context(item.finding, route.repo);
                    let draft = sentinel::render::issue_with_explanation(
                        item.finding,
                        *route,
                        context,
                        explanation.as_ref(),
                    );
                    features::sentinel::PlannedActiveDecision::Open {
                        write: features::sentinel::suggestions::SentinelWrite {
                            audience: context.audience,
                            write: features::sentinel::SentinelWritePayload::Open {
                                repo: route.repo.to_string(),
                                title: draft.title,
                                body: draft.body,
                                labels: draft.labels,
                            },
                        },
                    }
                },
                sentinel::triage::Decision::Comment { entry, .. } => {
                    let context = context(item.finding, entry.repo());
                    let body = sentinel::render::recurrence_comment_with_explanation(
                        item.finding,
                        context,
                        explanation.as_ref(),
                    );
                    features::sentinel::PlannedActiveDecision::Comment {
                        entry: (*entry).clone(),
                        write: features::sentinel::suggestions::SentinelWrite {
                            audience: context.audience,
                            write: features::sentinel::SentinelWritePayload::Comment {
                                repo: entry.repo().to_string(),
                                number: entry.number(),
                                body,
                            },
                        },
                    }
                },
                sentinel::triage::Decision::Reopen { entry, .. } => {
                    let context = context(item.finding, entry.repo());
                    let body = sentinel::render::regression_comment_with_explanation(
                        item.finding,
                        context,
                        explanation.as_ref(),
                    );
                    features::sentinel::PlannedActiveDecision::Reopen {
                        entry: (*entry).clone(),
                        write: features::sentinel::suggestions::SentinelWrite {
                            audience: context.audience,
                            write: features::sentinel::SentinelWritePayload::Reopen {
                                repo: entry.repo().to_string(),
                                number: entry.number(),
                                body,
                            },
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
                grade: item.grade,
                decision,
                explanation: explanation.map(Box::new),
            });
        }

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
                        write: Box::new(features::sentinel::suggestions::SentinelWrite {
                            audience: sentinel::render::Audience::Public,
                            write: features::sentinel::SentinelWritePayload::Quiet {
                                repo: entry.repo().to_string(),
                                number: entry.number(),
                                body,
                                close: *close,
                            },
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
            limits: self.config.policy().limits(),
            withdraw_after: self.config.policy().withdraw_after(),
            quiet_after: self.config.policy().quiet_after(),
            over: Vec::new(),
            study: None,
        }
    }

    async fn explain_new_suggestions(
        &self,
        plan: &sentinel::triage::Plan<'_>,
        visibilities: &features::sentinel::suggestions::Visibilities,
        now: time::OffsetDateTime,
    ) -> Vec<Option<sentinel::explain::Explanation>> {
        let nothing = vec![None; plan.items().len()];
        let wanted: Vec<Option<(sentinel::explain::PlannedAction, sentinel::render::Context<'_>)>> =
            plan.items()
                .iter()
                .map(|item| {
                    if item.waiting || !item.finding.can_be_explained() {
                        return None;
                    }
                    let (action, repo) = match &item.decision {
                        sentinel::triage::Decision::Open { route } => {
                            (sentinel::explain::PlannedAction::Open, route.repo)
                        },
                        sentinel::triage::Decision::Comment { entry, .. } => {
                            (sentinel::explain::PlannedAction::Comment, entry.repo())
                        },
                        sentinel::triage::Decision::Reopen { entry, .. } => {
                            (sentinel::explain::PlannedAction::Reopen, entry.repo())
                        },
                        sentinel::triage::Decision::Keep { .. }
                        | sentinel::triage::Decision::Held(_) => return None,
                    };
                    let context = features::sentinel::suggestions::render_context(
                        &self.config,
                        item.finding,
                        repo,
                        visibilities,
                        now,
                    );
                    context.audience.explained().then_some((action, context))
                })
                .collect();
        let Some(model) = self.configured.model.as_ref() else {
            return nothing;
        };
        if wanted.iter().all(Option::is_none) {
            return nothing;
        }
        let can_call = {
            let mut budget = self.configured.model_budget.lock().await;
            budget.clamp_limit(self.config.policy().max_model_calls_per_day());
            budget.can_call(now)
        };
        if !can_call {
            return nothing;
        }
        let private = wanted
            .iter()
            .flatten()
            .any(|(_, context)| context.audience == sentinel::render::Audience::Private);
        let everything = match self.configured.mcp.as_ref().filter(|_| private) {
            Some(mcp) => {
                let (gathered, warnings) = mcp.gather_context().await;
                for warning in warnings {
                    tracing::warn!(%warning, "sentinel MCP context warning");
                }
                gathered
            },
            None => sentinel::explain::McpContext::default(),
        };
        let nothing_else = sentinel::explain::McpContext::default();

        let mut packets = Vec::new();
        let mut slots = Vec::with_capacity(wanted.len());
        {
            let mut budget = self.configured.model_budget.lock().await;
            for (item, wanted) in plan.items().iter().zip(wanted) {
                let Some((action, context)) = wanted.filter(|_| budget.try_reserve(now)) else {
                    slots.push(false);
                    continue;
                };
                let mcp_context = if context.audience == sentinel::render::Audience::Private {
                    &everything
                } else {
                    &nothing_else
                };
                packets.push(sentinel::explain::EvidencePacket::build(
                    item.finding,
                    action,
                    context,
                    mcp_context,
                ));
                slots.push(true);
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

impl SentinelRuntime {
    #[must_use]
    pub fn new(
        configured: Option<Configured>,
        connector: std::sync::Arc<crate::data_sources::GrafanaConnector>,
        cipher: std::sync::Arc<seal::Cipher>,
    ) -> Self {
        Self { configured, connector, cipher, sweep_lock: tokio::sync::Mutex::new(()) }
    }

    #[must_use]
    pub const fn configured(&self) -> Option<&Configured> {
        self.configured.as_ref()
    }

    pub async fn run_sweep(
        &self,
        pool: &database::Pool,
        trigger: features::sentinel::Trigger,
    ) -> Result<features::sentinel::SweepSummary, features::sentinel::SweepError> {
        let outcome = match self.sweep_lock.try_lock() {
            Ok(sweep_guard) => {
                let sweep = self.run_sweep_locked(pool, trigger);
                let result = tokio::time::timeout(SWEEP_TIMEOUT, sweep).await;
                drop(sweep_guard);
                result.unwrap_or(Err(features::sentinel::SweepError::TimedOut))
            },
            Err(_) => Err(features::sentinel::SweepError::AlreadyRunning),
        };
        features::metrics::record_sentinel_sweep(trigger, &outcome);
        remember_check(pool, &outcome).await;
        outcome
    }

    async fn run_sweep_locked(
        &self,
        pool: &database::Pool,
        trigger: features::sentinel::Trigger,
    ) -> Result<features::sentinel::SweepSummary, features::sentinel::SweepError> {
        let features::sentinel::SweepHistory {
            now,
            control,
            tracked,
            suggested,
            explained_at,
            changes,
        } = features::sentinel::load_history(pool)
            .await
            .map_err(features::sentinel::SweepError::Database)?;
        if control.paused() {
            return Err(features::sentinel::SweepError::Paused);
        }
        let slow_due = control
            .slow_swept_at
            .is_none_or(|at| now - at >= features::sentinel::suggestions::SLOW_SWEEP_EVERY);
        let slow = slow_due || trigger == features::sentinel::Trigger::Person;
        if let Some(configured) = &self.configured {
            configured.model_budget.lock().await.learn(explained_at, now);
        }
        let planner = self.configured.as_ref().map(|configured| configured.planner(&changes));
        let config = planner.as_ref().map(|planner| &*planner.config);
        let scope = if slow {
            features::sentinel::signals::Scope::All
        } else {
            features::sentinel::signals::Scope::Fast
        };
        let mut loaded = features::sentinel::signals::load(pool, config, scope)
            .await
            .map_err(features::sentinel::SweepError::Ledger)?;
        features::sentinel::learning::tune_project_probes(&mut loaded.project_probes, &changes);
        let sources = self.connected_grafanas(&loaded.connections);
        let project_probes =
            crate::sentinel::sweep::observe_project_probes(loaded.project_probes, &sources, now);
        let (mut observed, project_observed, ledger_result) = if let Some(planner) = &planner {
            let configured = planner.configured;
            let configured_probes =
                crate::sentinel::sweep::observe(&planner.config, &configured.grafana, now, slow);
            let (observed, project_observed, ledger) = tokio::join!(
                configured_probes,
                project_probes,
                crate::sentinel::sweep::fetch_ledger(
                    &planner.config,
                    &configured.github,
                    configured.login.as_deref(),
                    loaded.repos,
                ),
            );
            (observed, project_observed, Some(ledger))
        } else {
            (crate::sentinel::sweep::Observed::default(), project_probes.await, None)
        };
        for (probe, error) in &project_observed.failures {
            tracing::warn!(probe = probe.as_str(), %error, "a project probe failed");
        }
        observed.findings.extend(project_observed.findings);
        observed.failures.extend(project_observed.failures);
        observed.findings.extend(loaded.findings);
        observed.failures.extend(loaded.failures);
        let study = if let Some(planner) = planner.as_ref().filter(|_| slow) {
            reflect(pool, planner, &changes, now, &mut observed).await
        } else {
            observed.skipped.push(sentinel::config::ProbeName::flaky_tests());
            observed.skipped.push(sentinel::config::ProbeName::weekly_digest());
            None
        };
        sentinel::learn::adjust(&mut observed.findings, &changes);
        let over = match &planner {
            Some(planner) => settle_restarts(pool, planner, &mut observed.findings, now)
                .await
                .map_err(features::sentinel::SweepError::Database)?,
            None => Vec::new(),
        };

        let findings_observed = u32::try_from(observed.findings.len()).unwrap_or(u32::MAX);
        let probe_failures = u32::try_from(observed.failures.len()).unwrap_or(u32::MAX);
        let failed_probes = observed
            .failures
            .iter()
            .take(features::checks::FAILED_PROBES_MAX)
            .map(|(probe, error)| features::checks::FailedProbe::new(probe, error))
            .collect();
        let mut unswept_probes = observed.skipped;
        unswept_probes.extend(loaded.skipped);
        unswept_probes.extend(observed.failures.into_iter().map(|(probe, _)| probe));
        let coverage = features::sentinel::Coverage::Sweep {
            unswept_probes: unswept_probes.clone(),
            started_at: now,
            slow,
        };
        let mut input = match planner.as_ref().zip(ledger_result) {
            Some((planner, ledger)) => {
                let (_, repo_ledgers) = ledger
                    .map_err(|error| features::sentinel::SweepError::Ledger(error.to_string()))?;
                let history = sentinel::triage::History {
                    tracked: &tracked,
                    suggested: &suggested,
                    unswept_probes: &unswept_probes,
                };
                let visibilities = &loaded.visibilities;
                planner
                    .prepare_plan(
                        now,
                        &observed.findings,
                        history,
                        visibilities,
                        repo_ledgers,
                        coverage,
                    )
                    .await
            },
            None => plan_without_github(now, observed.findings, &tracked, coverage),
        };
        input.study = study;
        input.over = over;
        let committed = pool
            .write(async move |connection| {
                features::sentinel::commit_plan(connection, &input).await
            })
            .await
            .map_err(features::sentinel::SweepError::Database)?;
        let features::sentinel::CommittedPlan { actions, tally, refusals } = match committed {
            features::sentinel::CommitPlanOutcome::Committed(plan) => plan,
            features::sentinel::CommitPlanOutcome::Paused => {
                return Err(features::sentinel::SweepError::Paused);
            },
        };
        Ok(features::sentinel::SweepSummary {
            findings_observed,
            probe_failures,
            failed_probes,
            tally,
            refusals,
            slow,
            actions,
        })
    }

    fn connected_grafanas(
        &self,
        connections: &[database::queries::data_sources::SealedConnection],
    ) -> crate::sentinel::sweep::ConnectedGrafanas {
        connections
            .iter()
            .map(|connection| (connection.id, self.connected_grafana(connection)))
            .collect()
    }

    fn connected_grafana(
        &self,
        connection: &database::queries::data_sources::SealedConnection,
    ) -> Result<crate::sentinel::grafana::Grafana, String> {
        let token = features::data_sources::open_token(&self.cipher, connection)
            .map_err(|_| "its saved token doesn't open: replace the token".to_owned())?;
        let target =
            features::data_sources::Target { base_url: &connection.base_url, token: &token };
        self.connector
            .grafana(target, crate::sentinel::http::Limits::default())
            .map_err(|error| error.to_string())
    }

    #[must_use]
    pub fn signals<'a>(&'a self, pool: &'a database::Pool) -> features::signals::Garimpo<'a> {
        features::signals::Garimpo { pool, cipher: &self.cipher, reader: self.connector.as_ref() }
    }

    #[must_use]
    pub fn config(&self) -> Option<&sentinel::config::Config> {
        self.configured.as_ref().map(|configured| configured.config.as_ref())
    }

    async fn asked(
        &self,
        grafana: features::fixes::Grafana<'_>,
        question: features::fixes::Question<'_>,
    ) -> Result<Vec<features::fixes::Sample>, String> {
        let connected;
        let grafana = match grafana {
            features::fixes::Grafana::Sentinel => {
                let configured = self.configured.as_ref();
                &configured.ok_or_else(|| "Sentinel isn't set up".to_owned())?.grafana
            },
            features::fixes::Grafana::Connected(connection) => {
                connected = self.connected_grafana(connection)?;
                &connected
            },
        };
        let uid = sentinel::config::DatasourceUid::parse(question.datasource_uid)
            .map_err(str::to_owned)?;
        let answered = match question.language {
            sentinel::check::Language::Promql => {
                grafana.prometheus_instant(&uid, question.query, question.at).await
            },
            sentinel::check::Language::Logql => {
                grafana.loki_instant(&uid, question.query, question.at).await
            },
            sentinel::check::Language::Traceql => {
                let start =
                    question.at - time::Duration::minutes(i64::from(question.window_minutes));
                let limit = crate::sentinel::sweep::tempo_search_limit(question.threshold);
                grafana.tempo_search(&uid, question.query, start, question.at, limit).await.map(
                    |traces| {
                        let count = u32::try_from(traces.len())
                            .unwrap_or_else(|_| unreachable!("a search has a limit"));
                        let labels = std::collections::BTreeMap::new();
                        vec![sentinel::sources::Sample::new(labels, f64::from(count))]
                    },
                )
            },
        };
        let samples = answered.map_err(|error| grafana.redact(&error.to_string()))?;
        Ok(samples
            .into_iter()
            .map(|sample| features::fixes::Sample {
                value: sample.value(),
                labels: sample.labels().clone(),
            })
            .collect())
    }
}

impl features::fixes::Eyes for SentinelRuntime {
    fn look<'a>(
        &'a self,
        grafana: features::fixes::Grafana<'a>,
        question: features::fixes::Question<'a>,
    ) -> features::fixes::Looking<'a> {
        Box::pin(self.asked(grafana, question))
    }
}

async fn remember_check(
    pool: &database::Pool,
    outcome: &Result<features::sentinel::SweepSummary, features::sentinel::SweepError>,
) {
    match outcome {
        Ok(summary) => {
            let report = features::checks::SweepReport::of(summary).to_json();
            features::checks::worked(pool, features::checks::Success::Sentinel { report }).await;
        },
        Err(
            features::sentinel::SweepError::AlreadyRunning | features::sentinel::SweepError::Paused,
        ) => {},
        Err(error) => {
            let source = database::types::inbox::CheckSource::Sentinel;
            features::checks::failed(pool, source, &error.to_string()).await;
        },
    }
}

async fn reflect(
    pool: &database::Pool,
    planner: &Planner<'_>,
    changes: &[sentinel::learn::Change],
    now: time::OffsetDateTime,
    observed: &mut crate::sentinel::sweep::Observed,
) -> Option<features::sentinel::learning::Study> {
    let flaky_tests = match find_flaky_tests(pool).await {
        Ok(findings) => {
            let count = u32::try_from(findings.len()).unwrap_or(u32::MAX);
            observed.findings.extend(findings);
            count
        },
        Err(error) => {
            tracing::warn!(%error, "Sentinel could not look for flaky tests");
            let probe = sentinel::config::ProbeName::flaky_tests();
            observed.failures.push((probe, error.to_string()));
            0
        },
    };
    let config = std::sync::Arc::clone(&planner.config);
    match features::sentinel::learning::study(pool, config, changes.to_vec()).await {
        Ok(study) => {
            let (scorecard, proposals) = (&study.scorecard, &study.proposals);
            observed.findings.extend(sentinel::learn::digest(
                scorecard,
                proposals,
                flaky_tests,
                now,
            ));
            Some(study)
        },
        Err(error) => {
            tracing::warn!(%error, "Sentinel could not learn from its outcomes");
            let probe = sentinel::config::ProbeName::weekly_digest();
            observed.failures.push((probe, error.to_string()));
            None
        },
    }
}

async fn find_flaky_tests(
    pool: &database::Pool,
) -> Result<Vec<sentinel::finding::Finding>, database::Error> {
    let mut seen = features::sentinel::flaky::observe(pool).await?;
    features::sentinel::flaky::remember(pool, &mut seen).await?;
    Ok(seen.findings)
}

async fn settle_restarts(
    pool: &database::Pool,
    planner: &Planner<'_>,
    findings: &mut Vec<sentinel::finding::Finding>,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, database::Error> {
    let known = features::sentinel::restarts::known(pool, findings).await?;
    let config = &planner.config;
    let of_this_config = |known: &sentinel::restarts::Known| {
        config.metric_probes().iter().any(|probe| probe.name() == known.finding.probe())
    };
    let known: Vec<_> = known.into_iter().filter(of_this_config).collect();
    let restarting = findings.iter().chain(known.iter().map(|known| &known.finding));
    let grafana = &planner.configured.grafana;
    let facts = crate::sentinel::sweep::restart_facts(config, grafana, restarting, now).await;
    let services = config.shared_services();
    Ok(sentinel::restarts::settle(findings, known, facts.as_ref(), services, now))
}

fn plan_without_github(
    now: time::OffsetDateTime,
    findings: Vec<sentinel::finding::Finding>,
    tracked: &[sentinel::triage::TrackedFinding],
    coverage: features::sentinel::Coverage,
) -> features::sentinel::CommitSweepInput {
    let pasts: std::collections::BTreeMap<_, _> =
        tracked.iter().map(|row| (row.fingerprint, row.past)).collect();
    let mut seen = std::collections::BTreeSet::new();
    features::sentinel::CommitSweepInput {
        ledger: Vec::new(),
        active_items: findings
            .into_iter()
            .filter(|finding| seen.insert(finding.fingerprint()))
            .map(|finding| features::sentinel::PlannedActiveItem {
                grade: pasts
                    .get(&finding.fingerprint())
                    .copied()
                    .unwrap_or_default()
                    .grade_now(&finding, now),
                finding,
                decision: features::sentinel::PlannedActiveDecision::Held {
                    hold: sentinel::triage::Hold::NoGithub,
                    entry: None,
                },
                explanation: None,
            })
            .collect(),
        quiet_items: Vec::new(),
        coverage,
        ledger_started_at: now,
        limits: sentinel::budget::Limits {
            per_hour: 0,
            per_day: 0,
            per_repo_per_hour: 0,
            per_repo_per_day: 0,
        },
        withdraw_after: time::Duration::hours(i64::from(sentinel::config::DEFAULT_WITHDRAW_HOURS)),
        quiet_after: time::Duration::DAY,
        over: Vec::new(),
        study: None,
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
        Box::pin(self.run_sweep(pool, features::sentinel::Trigger::Person))
    }
}
