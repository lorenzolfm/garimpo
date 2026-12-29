#[tokio::test]
async fn commit_plan_batches_queries_and_preserves_outcomes_for_large_sweep() {
    fn make_fingerprint(index: u32) -> sentinel::fingerprint::Fingerprint {
        sentinel::fingerprint::Fingerprint::parse(&format!("{index:016x}")).unwrap()
    }

    fn db_fingerprint(
        fp: sentinel::fingerprint::Fingerprint,
    ) -> database::types::sentinel::SentinelFingerprint {
        database::types::sentinel::SentinelFingerprint::parse(fp.to_string()).unwrap()
    }

    fn make_finding(
        index: u32,
        severity: sentinel::finding::Severity,
    ) -> sentinel::finding::Finding {
        let fingerprint = make_fingerprint(index);
        let probe = sentinel::config::ProbeName::parse("probe-a").unwrap();
        let subject = sentinel::finding::Subject::from_label(Some("garimpo"));
        let evidence: sentinel::finding::Evidence = serde_json::from_value(serde_json::json!({
            "kind": "alert",
            "alertname": format!("alert-{index}"),
            "labels": [],
            "starts_at": "2026-01-01T00:00:00Z",
        }))
        .unwrap();
        sentinel::finding::Finding::from_parts(
            fingerprint,
            probe,
            sentinel::finding::ProbeKind::Alert,
            subject,
            severity,
            &format!("finding {index}"),
            None,
            evidence,
        )
    }

    fn make_open_write(index: u32) -> features::sentinel::suggestions::SentinelWrite {
        features::sentinel::suggestions::SentinelWrite {
            audience: sentinel::render::Audience::Public,
            write: features::sentinel::SentinelWritePayload::Open {
                repo: "acme/ops".to_owned(),
                title: format!("Issue for finding {index}"),
                body: format!("Body for finding {index}"),
                labels: vec!["sentinel".to_owned()],
            },
        }
    }

    fn make_quiet_write(number: u64) -> features::sentinel::suggestions::SentinelWrite {
        features::sentinel::suggestions::SentinelWrite {
            audience: sentinel::render::Audience::Public,
            write: features::sentinel::SentinelWritePayload::Quiet {
                repo: "acme/ops".to_owned(),
                number,
                body: "Finding went quiet.".to_owned(),
                close: false,
            },
        }
    }

    fn make_ledger_entry(
        fp: sentinel::fingerprint::Fingerprint,
        number: u64,
        at: time::OffsetDateTime,
    ) -> sentinel::ledger::LedgerEntry {
        let repo = sentinel::config::Repo::parse("acme/ops").unwrap();
        let probe = sentinel::config::ProbeName::parse("probe-a").unwrap();
        let url = format!("https://github.com/acme/ops/issues/{number}");
        let body = sentinel::ledger::marker(fp, &probe);
        let snapshot = sentinel::ledger::IssueSnapshot {
            repo: &repo,
            number,
            url: &url,
            author: "garimpo",
            body: &body,
            has_label: true,
            is_pull_request: false,
            state: "open",
            state_reason: None,
            created_at: at,
            updated_at: at,
        };
        sentinel::ledger::entry(&snapshot, "garimpo").unwrap()
    }

    fn make_issue_link(
        number: i64,
        at: time::OffsetDateTime,
    ) -> database::queries::sentinel::IssueLink {
        database::queries::sentinel::IssueLink {
            reference: database::queries::sentinel::IssueRef {
                repo: database::types::sentinel::SentinelRepo::parse("acme/ops".to_owned())
                    .unwrap(),
                number: database::types::PositiveBigint::try_from(number).unwrap(),
                url: database::types::NonEmptyText::try_from(format!(
                    "https://github.com/acme/ops/issues/{number}"
                ))
                .unwrap(),
            },
            created_at: at,
            updated_at: at,
        }
    }

    fn observed_row(
        index: u32,
        state: database::types::sentinel::SentinelFindingState,
        issue: Option<database::queries::sentinel::IssueLink>,
        seen_at: time::OffsetDateTime,
    ) -> database::queries::sentinel::UpsertObservedFinding {
        let fp = db_fingerprint(make_fingerprint(index));
        database::queries::sentinel::UpsertObservedFinding {
            fingerprint: fp,
            probe: database::types::sentinel::SentinelProbeName::parse("probe-a".to_owned())
                .unwrap(),
            kind: database::types::sentinel::SentinelProbeKind::Alert,
            subject: database::types::sentinel::SentinelSubject::parse("garimpo".to_owned())
                .unwrap(),
            severity: database::types::sentinel::SentinelSeverity::Warning,
            title: database::types::sentinel::SentinelTitle::parse(format!("finding {index}"))
                .unwrap(),
            state,
            issue,
            hold_reason: None,
            mute_reason: None,
            runbook: None,
            evidence_json: serde_json::json!({ "kind": "alert" }),
            seen_at,
        }
    }

    let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let connections = std::num::NonZeroU16::new(2).unwrap();
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();

    let base_time = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
    let old_time = base_time - time::Duration::hours(3);
    let clock: std::sync::Arc<database::Clock> = std::sync::Arc::new(move || base_time);
    let setup_pool =
        database::testing::pool_with_clock(test_database.url(), connections, wait, clock.clone())
            .unwrap();

    Box::pin(database::within(
        database::Budget::of(1),
        setup_pool.write(async move |connection| {
            let now = connection.now().get();
            assert_eq!(now, base_time);
            for index in 40..70_u32 {
                let row = observed_row(
                    index,
                    database::types::sentinel::SentinelFindingState::Open,
                    Some(make_issue_link(i64::from(index), old_time)),
                    old_time,
                );
                drop(database::queries::sentinel::upsert_observed_finding(connection, &row).await?);
            }
            let existing_keeps: Vec<_> = (40..60_u32)
                .map(|index| database::queries::sentinel::NewSentinelAction {
                    fingerprint: db_fingerprint(make_fingerprint(index)),
                    kind: database::types::sentinel::SentinelActionKind::Keep,
                    status: database::types::sentinel::SentinelActionStatus::Recorded,
                    reason: None,
                    issue: None,
                    payload_json: None,
                    grade: None,
                    explained: false,
                    created_at: old_time,
                    completed_at: Some(old_time),
                })
                .collect();
            drop(database::queries::sentinel::insert_actions(connection, &existing_keeps).await?);

            for index in 70..90_u32 {
                let row = observed_row(
                    index,
                    database::types::sentinel::SentinelFindingState::Held,
                    None,
                    old_time,
                );
                drop(database::queries::sentinel::upsert_observed_finding(connection, &row).await?);
            }
            let existing_waiting: Vec<_> = (70..90_u32)
                .map(|index| database::queries::sentinel::NewSentinelAction {
                    fingerprint: db_fingerprint(make_fingerprint(index)),
                    kind: database::types::sentinel::SentinelActionKind::Open,
                    status: database::types::sentinel::SentinelActionStatus::Suggested,
                    reason: None,
                    issue: None,
                    payload_json: Some(serde_json::to_value(make_open_write(index)).unwrap()),
                    grade: None,
                    explained: false,
                    created_at: old_time,
                    completed_at: None,
                })
                .collect();
            drop(database::queries::sentinel::insert_actions(connection, &existing_waiting).await?);

            let stale_pending_finding = observed_row(
                90,
                database::types::sentinel::SentinelFindingState::Held,
                None,
                old_time,
            );
            drop(
                database::queries::sentinel::upsert_observed_finding(
                    connection,
                    &stale_pending_finding,
                )
                .await?,
            );
            let stale_pending = database::queries::sentinel::NewSentinelAction {
                fingerprint: db_fingerprint(make_fingerprint(90)),
                kind: database::types::sentinel::SentinelActionKind::FileIssue,
                status: database::types::sentinel::SentinelActionStatus::Enqueued,
                reason: None,
                issue: None,
                payload_json: Some(serde_json::to_value(make_open_write(90)).unwrap()),
                grade: None,
                explained: false,
                created_at: old_time,
                completed_at: None,
            };
            drop(database::queries::sentinel::insert_action(connection, &stale_pending).await?);

            for index in 200..210_u32 {
                let row = observed_row(
                    index,
                    database::types::sentinel::SentinelFindingState::Open,
                    Some(make_issue_link(i64::from(index), old_time)),
                    old_time,
                );
                drop(database::queries::sentinel::upsert_observed_finding(connection, &row).await?);
            }

            for index in 300..315_u32 {
                let row = observed_row(
                    index,
                    database::types::sentinel::SentinelFindingState::Held,
                    None,
                    old_time,
                );
                drop(database::queries::sentinel::upsert_observed_finding(connection, &row).await?);
                if index < 308 {
                    drop(
                        database::queries::sentinel::snooze_finding(
                            connection,
                            &db_fingerprint(make_fingerprint(index)),
                            now + time::Duration::hours(2),
                        )
                        .await?,
                    );
                }
            }
            let misfit_waiting: Vec<_> = (300..315_u32)
                .map(|index| database::queries::sentinel::NewSentinelAction {
                    fingerprint: db_fingerprint(make_fingerprint(index)),
                    kind: database::types::sentinel::SentinelActionKind::Open,
                    status: database::types::sentinel::SentinelActionStatus::Suggested,
                    reason: None,
                    issue: None,
                    payload_json: Some(serde_json::to_value(make_open_write(index)).unwrap()),
                    grade: None,
                    explained: false,
                    created_at: old_time,
                    completed_at: None,
                })
                .collect();
            drop(database::queries::sentinel::insert_actions(connection, &misfit_waiting).await?);
            Ok(())
        }),
    ))
    .await
    .unwrap();

    let count_statements = || -> u64 {
        meters.force_flush().unwrap();
        let exported = metrics.get_finished_metrics().unwrap();
        let Some(last) = exported.last() else {
            return 0;
        };
        last.scope_metrics()
            .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
            .filter(|metric| metric.name() == "db.client.operation.duration")
            .flat_map(|metric| {
                let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                    opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
                ) = metric.data()
                else {
                    panic!("db.client.operation.duration is a histogram");
                };
                histogram.data_points().cloned().collect::<Vec<_>>()
            })
            .map(|point| point.count())
            .sum()
    };

    let observed_pool =
        database::testing::pool_with_clock(test_database.url(), connections, wait, clock).unwrap();
    let expected_order: Vec<_> = (0..100_u32)
        .chain(200..210_u32)
        .map(|index| db_fingerprint(make_fingerprint(index)))
        .collect();

    let before = count_statements();
    let outcome = Box::pin(database::within(
        database::Budget::of(1),
        observed_pool.write(async move |connection| {
            let now = connection.now().get();
            let ledger: Vec<_> = (40..70_u32)
                .map(|index| make_ledger_entry(make_fingerprint(index), u64::from(index), old_time))
                .collect();
            let mut active_items = Vec::with_capacity(100);
            for index in 0..40_u32 {
                active_items.push(features::sentinel::PlannedActiveItem {
                    finding: make_finding(index, sentinel::finding::Severity::Info),
                    grade: sentinel::grade::Grade::Low,
                    decision: features::sentinel::PlannedActiveDecision::Held {
                        hold: sentinel::triage::Hold::BelowSeverity,
                        entry: None,
                    },
                    explanation: None,
                });
            }
            for (offset, index) in (40..70_u32).enumerate() {
                active_items.push(features::sentinel::PlannedActiveItem {
                    finding: make_finding(index, sentinel::finding::Severity::Warning),
                    grade: sentinel::grade::Grade::Medium,
                    decision: features::sentinel::PlannedActiveDecision::Keep {
                        entry: ledger[offset].clone(),
                    },
                    explanation: None,
                });
            }
            for index in 70..80_u32 {
                active_items.push(features::sentinel::PlannedActiveItem {
                    finding: make_finding(index, sentinel::finding::Severity::Warning),
                    grade: sentinel::grade::Grade::Medium,
                    decision: features::sentinel::PlannedActiveDecision::Open {
                        write: make_open_write(index),
                    },
                    explanation: None,
                });
            }
            for index in 80..90_u32 {
                active_items.push(features::sentinel::PlannedActiveItem {
                    finding: make_finding(index, sentinel::finding::Severity::Info),
                    grade: sentinel::grade::Grade::Low,
                    decision: features::sentinel::PlannedActiveDecision::Held {
                        hold: sentinel::triage::Hold::BelowSeverity,
                        entry: None,
                    },
                    explanation: None,
                });
            }
            for index in 90..100_u32 {
                active_items.push(features::sentinel::PlannedActiveItem {
                    finding: make_finding(index, sentinel::finding::Severity::Warning),
                    grade: sentinel::grade::Grade::Medium,
                    decision: features::sentinel::PlannedActiveDecision::Open {
                        write: make_open_write(index),
                    },
                    explanation: None,
                });
            }
            let quiet_items: Vec<_> = (200..210_u32)
                .map(|index| {
                    let fp = make_fingerprint(index);
                    let entry = make_ledger_entry(fp, u64::from(index), old_time);
                    features::sentinel::PlannedQuietItem {
                        last_seen: old_time,
                        fingerprint: fp,
                        decision: features::sentinel::PlannedQuietDecision::Quiet {
                            entry: Box::new(entry),
                            write: Box::new(make_quiet_write(u64::from(index))),
                        },
                    }
                })
                .collect();
            let input = features::sentinel::CommitSweepInput {
                ledger_started_at: now,
                limits: sentinel::budget::Limits {
                    per_hour: 3,
                    per_day: 100,
                    per_repo_per_hour: 3,
                    per_repo_per_day: 100,
                },
                withdraw_after: time::Duration::HOUR,
                quiet_after: time::Duration::HOUR,
                ledger,
                active_items,
                quiet_items,
                over: Vec::new(),
                coverage: features::sentinel::Coverage::Sweep {
                    started_at: now,
                    slow: false,
                    unswept_probes: Vec::new(),
                },
                study: None,
            };
            features::sentinel::commit_plan(connection, &input).await
        }),
    ))
    .await
    .unwrap();
    let after = count_statements();
    let statement_count = after - before;

    let features::sentinel::CommitPlanOutcome::Committed(committed) = outcome else {
        panic!("expected committed plan");
    };
    assert_eq!(committed.tally.opened, 3);
    assert_eq!(committed.tally.waiting, 10);
    assert_eq!(committed.tally.kept, 30);
    assert_eq!(committed.tally.held, 67);
    assert_eq!(committed.tally.quieted, 0);
    assert_eq!(committed.actions.len(), expected_order.len());
    let actual_order: Vec<_> =
        committed.actions.iter().map(|action| action.fingerprint.clone()).collect();
    assert_eq!(actual_order, expected_order);

    assert!(
        statement_count <= 150,
        "commit_plan ran {statement_count} SQL statements for 100 active + 10 quiet + 15 misfits"
    );

    let (
        waiting_after,
        snoozed_actions,
        sightings_first,
        deduped_keep,
        new_keep,
        reconciled_actions,
        quiet_finding,
    ) = Box::pin(database::within(
        database::Budget::of(1),
        observed_pool.read(async move |connection| {
            let waiting = database::queries::sentinel::list_waiting_kinds(connection).await?;
            let mut snoozed = Vec::new();
            for index in 300..308_u32 {
                snoozed.push(
                    database::queries::sentinel::list_actions_for_finding(
                        connection,
                        &db_fingerprint(make_fingerprint(index)),
                    )
                    .await?,
                );
            }
            let sightings = database::queries::sentinel::list_sightings_for_finding(
                connection,
                &db_fingerprint(make_fingerprint(0)),
            )
            .await?;
            let deduped_keep = database::queries::sentinel::list_actions_for_finding(
                connection,
                &db_fingerprint(make_fingerprint(40)),
            )
            .await?;
            let new_keep = database::queries::sentinel::list_actions_for_finding(
                connection,
                &db_fingerprint(make_fingerprint(60)),
            )
            .await?;
            let reconciled = database::queries::sentinel::list_actions_for_finding(
                connection,
                &db_fingerprint(make_fingerprint(90)),
            )
            .await?;
            let quiet_finding = database::queries::sentinel::get_finding(
                connection,
                &db_fingerprint(make_fingerprint(200)),
            )
            .await?
            .unwrap();
            Ok((waiting, snoozed, sightings, deduped_keep, new_keep, reconciled, quiet_finding))
        }),
    ))
    .await
    .unwrap();

    assert_eq!(waiting_after.len(), 20);
    for actions in snoozed_actions {
        assert_eq!(actions[0].status, database::types::sentinel::SentinelActionStatus::Withdrawn);
        assert_eq!(actions[0].reason.as_deref(), Some("the finding was snoozed"));
    }
    assert_eq!(sightings_first.len(), 1);
    assert_eq!(deduped_keep.len(), 1);
    assert_eq!(new_keep.len(), 1);
    assert_eq!(reconciled_actions.len(), 2);
    assert_eq!(
        reconciled_actions[0].status,
        database::types::sentinel::SentinelActionStatus::Suggested
    );
    assert_eq!(
        reconciled_actions[1].status,
        database::types::sentinel::SentinelActionStatus::Failed
    );
    assert_eq!(*quiet_finding.absent_sweeps, 1);
}
