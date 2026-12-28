use garimpo::outbox::Outside as _;
use hmac::Mac as _;

const WEBHOOK_SECRET: &str = "metrics-test-webhook-secret";
const REPO_ID: i64 = 909_106;
const INSTALLATION_ID: i64 = 777_106;
const APP_ID: u64 = 123_106;
const DETAILS_BASE: &str = "https://garimpo.tail174781.ts.net";
const HEAD_SHA: &str = "1111111111111111111111111111111111111111";
const BASE_SHA: &str = "2222222222222222222222222222222222222222";
const DELIVERY_ID: &str = "delivery-metrics-e2e-106";

const TEST_PKCS1_BODY: &str = concat!(
    "MIIEowIBAAKCAQEAsLlVmiqtgAiSOIzJwUXwnNgXTW7g9ylwlWY9cif/Iws20EJ5",
    "6uYBxto4b1eq6VjHeb/OHVyk3Aq/LkOqC3zVJ0IvRTIK2xAU4o6OhAoSY1nb0wdd",
    "kIox2uPp3Zji9WnfuZ6Qr7zsCEKAEvLOE2KMcvp+865SCk/UBC1KjFbgnRDOM5yF",
    "DAFIIh3Qlg3MwajY5iq+VDFHblDcZXCocbmQFk1Q138tpPYYDN5srXYpzBp+r4TH",
    "qDyL9iihactCn4I0wgSDWCSZpYMpbXO/6CwqubPwIBoHZneKbqdwgm/z4KvSnjN3",
    "fXUip0aR2hncJ6Sq2Miz+eY/EkjqQG7InzYNBwIDAQABAoIBABf0x7niVyqn/spT",
    "q3XbuUZJtL72bOCUaYKXHXVAHsHtXzzUBhrlmxANvOC7DZwcQM4sRhCM4nxBqLDo",
    "00BDZ9GukyHaKsaPY4VitccIZn25TKdKtFBHq4J0qtszQnDqLT3IVOy9u3FTMnFf",
    "ILhX/5oGgvcdhlmHgMIgMZ7cmA4yYwz7oa0ogXjtbFYp/edh5kEqcai7pNt8h/M4",
    "ZmOu0bnwf5ucHxtK5WvkywZzh63bru3M0+XNuJ2tkLb96zvTkqcAqylX3cQu6g3O",
    "ztClFMcZJoxOD5S4qIpzJ72P4ahwMklS3xKnUQngC2LQksP/ubznaEI+dYTBlyLh",
    "2sQ7KsECgYEA6wz35Qo9S4nbezstJT+GR7MVWRccF4MPPQElwbSAnP/dJnx7XuCX",
    "gQ+62ark0ZPnFINkc9MtXxZD1xO+BgFbZBHnFhCPQFPVioAhWOqp64OA/H3ZRsOn",
    "7yIgPLqzUq2bzvarq9ygtQc4LbDxUcajtzbv3BaqAtIpeRY22YLc7w8CgYEAwHmO",
    "L/K37Gqlie1Pa6WkTn0thPWyedPu4TbeZF+1gjkRfVeQlM50eCITH2wwzska9Mqe",
    "1ncSrcGhwN5VGNX5Nve2jLBFRDl0CjdpUl+3V6RzViReJd9RPdiU+IOghyQGXnAr",
    "sERR1/qfPbIXqqLc0v6Z4EEYvbbBKOGS8dEkAokCgYAh7qRWz0yb/BHQT3Gr/+it",
    "rx+01c47YrMvdlvyA9HRWGqfpLbWsouMmS27QJ151+UzI+i7g8/3+yneAb6b9VQx",
    "NRhsKgXUHoYkUWz+/hl7o2dai/xy58n1jrKisb0zgVaN4TRVQit9Fsa4aePcj1WR",
    "HIAyAJ+Yeqh8D4XpjqfAZwKBgQCR55NxpXznKrDyLYLXB2nWVe37rITu9UlQUFel",
    "nyfo33nymj5vj1Ga/7mfSFR3bNuSVUazLPBr5yzHF8NKYGna0U0AuV7IqQTd+cNN",
    "PmGtfmwwEMGN1Aux5kyHVsCJsTViwYVcyW2BW+r6ydZG886R446iALbQmYkzhEvw",
    "I6o4gQKBgH6mGwLYH0ri8WNrOwlGp1yZKR1Yh49nDcWbgB3vWeqHgpnqm0d2Tme9",
    "gHMD4cnG+pdSSXpZHVLyuy2tIzPbtzotLfnB739WS+IH/kJvw/3sMSYtsA40q05t",
    "0XeOVQY63S8dsNCZuRLu5H6f1AquwhM+Ht62I2QyPsaLvSQVFPK4",
);

fn test_private_key() -> garimpo::github::AppPrivateKey {
    let pem = format!(
        "-----BEGIN {}-----\n{}\n-----END {}-----\n",
        "RSA PRIVATE KEY", TEST_PKCS1_BODY, "RSA PRIVATE KEY"
    );
    garimpo::github::AppPrivateKey::from_pem(&pem).unwrap()
}

struct OneMissed {
    delivered_at: time::OffsetDateTime,
    payload: Vec<u8>,
}

impl features::webhook_recovery::HookDeliveries for OneMissed {
    fn list_hook_deliveries<'a>(
        &'a self,
        cursor: Option<&'a str>,
    ) -> features::webhook_recovery::HookAnswer<'a, features::webhook_recovery::HookDeliveryPage>
    {
        assert_eq!(cursor, None);
        let missed = features::webhook_recovery::HookDelivery {
            repository_id: None,
            id: 1,
            guid: database::queries::github_webhook_deliveries::WebhookDeliveryId::parse(
                "delivery-metrics-missed",
            )
            .unwrap(),
            event: database::queries::github_webhook_deliveries::WebhookEventName::parse(
                "pull_request",
            )
            .unwrap(),
            action: Some("opened".to_owned()),
            delivered_at: self.delivered_at,
            status_code: Some(503),
        };
        Box::pin(async move {
            Ok(features::webhook_recovery::HookDeliveryPage {
                deliveries: vec![missed],
                next_cursor: None,
            })
        })
    }

    fn fetch_hook_payload(&self, id: u64) -> features::webhook_recovery::HookAnswer<'_, Vec<u8>> {
        assert_eq!(id, 1);
        Box::pin(async move { Ok(self.payload.clone()) })
    }
}

fn sign_webhook(secret: &str, body: &[u8]) -> String {
    let mut mac =
        <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    let digest = mac.finalize().into_bytes();
    let mut hex = String::with_capacity("sha256=".len() + digest.len() * 2);
    hex.push_str("sha256=");
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut hex, "{byte:02x}").unwrap();
    }
    hex
}

fn attrs_map<'a>(
    attributes: impl Iterator<Item = &'a opentelemetry::KeyValue>,
) -> std::collections::BTreeMap<String, String> {
    attributes.map(|kv| (kv.key.as_str().to_owned(), kv.value.as_str().into_owned())).collect()
}

fn latest_resource_metrics(
    meters: &opentelemetry_sdk::metrics::SdkMeterProvider,
    exporter: &opentelemetry_sdk::metrics::InMemoryMetricExporter,
) -> opentelemetry_sdk::metrics::data::ResourceMetrics {
    meters.force_flush().unwrap();
    exporter.get_finished_metrics().unwrap().pop().expect("at least one metric export")
}

fn u64_gauge_points(
    exported: &opentelemetry_sdk::metrics::data::ResourceMetrics,
    name: &str,
) -> Vec<(std::collections::BTreeMap<String, String>, u64)> {
    exported
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| metric.name() == name)
        .flat_map(|metric| {
            let opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
                opentelemetry_sdk::metrics::data::MetricData::Gauge(gauge),
            ) = metric.data()
            else {
                panic!("{name} must be a u64 gauge");
            };
            gauge
                .data_points()
                .map(|point| (attrs_map(point.attributes()), point.value()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn u64_counter_points(
    exported: &opentelemetry_sdk::metrics::data::ResourceMetrics,
    name: &str,
) -> Vec<(std::collections::BTreeMap<String, String>, u64)> {
    exported
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| metric.name() == name)
        .flat_map(|metric| {
            let opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
                opentelemetry_sdk::metrics::data::MetricData::Sum(sum),
            ) = metric.data()
            else {
                panic!("{name} must be a u64 counter");
            };
            sum.data_points()
                .map(|point| (attrs_map(point.attributes()), point.value()))
                .collect::<Vec<_>>()
        })
        .collect()
}

type Attrs = std::collections::BTreeMap<String, String>;

struct HistogramPoint {
    attrs: Attrs,
    count: u64,
    sum: f64,
    bounds: Vec<f64>,
}

fn assert_sentinel_metrics(exported: &opentelemetry_sdk::metrics::data::ResourceMetrics) {
    let mut sweeps = u64_counter_points(exported, features::metrics::SENTINEL_SWEEPS);
    sweeps.sort();
    let sweep = |trigger, result| {
        let labels = [
            (features::metrics::ATTR_SENTINEL_TRIGGER, trigger),
            (features::metrics::ATTR_SENTINEL_RESULT, result),
        ];
        (bt(&labels), 1)
    };
    assert_eq!(sweeps, [sweep("schedule", "finished"), sweep("person", "paused")]);
    assert_eq!(
        u64_counter_points(exported, features::metrics::SENTINEL_PROBE_FAILURES),
        [(bt(&[]), 2)]
    );
    assert_eq!(
        u64_counter_points(exported, features::metrics::SENTINEL_BUDGET_REFUSALS),
        [(bt(&[(features::metrics::ATTR_SENTINEL_BUDGET, "hour")]), 3)]
    );
    let findings = u64_gauge_points(exported, features::metrics::SENTINEL_FINDINGS);
    assert_eq!(findings.len(), 6);
    assert!(findings.iter().all(|(_, count)| *count == 0), "{findings:?}");
    for gauge in [
        features::metrics::SENTINEL_SUGGESTIONS_WAITING,
        features::metrics::SENTINEL_SUGGESTIONS_LAST_DAY,
        features::metrics::SENTINEL_PAUSED,
    ] {
        assert_eq!(u64_gauge_points(exported, gauge), [(bt(&[]), 0)], "{gauge}");
    }
    let labelled = |gauge, label, counts: &[(&str, u64)]| {
        let mut points = u64_gauge_points(exported, gauge);
        points.sort();
        let expected: Vec<_> =
            counts.iter().map(|(value, count)| (bt(&[(label, value)]), *count)).collect();
        assert_eq!(points, expected, "{gauge}");
    };
    labelled(
        features::metrics::SENTINEL_OUTCOMES,
        features::metrics::ATTR_SENTINEL_OUTCOME,
        &[("acted", 3), ("dismissed", 1), ("ignored", 0), ("undecided", 1)],
    );
    labelled(
        features::metrics::SENTINEL_FIXES,
        features::metrics::ATTR_SENTINEL_FIX,
        &[("gone", 2), ("reduced", 0), ("too_early", 0), ("unchanged", 1), ("unknown", 0)],
    );
    for (gauge, expected) in [
        (features::metrics::SENTINEL_PRECISION, 0.75),
        (features::metrics::SENTINEL_TIME_TO_ACTION, 5_400.0),
    ] {
        assert_eq!(f64_gauge_points(exported, gauge), [(bt(&[]), expected)], "{gauge}");
    }
}

async fn store_scorecard(pool: &database::Pool) {
    let until = pool.now().get();
    let scorecard = sentinel::learn::Scorecard {
        since: until - sentinel::learn::WINDOW,
        until,
        first_raised: Some(until - time::Duration::DAY),
        total: sentinel::learn::Tallies {
            raised: 5,
            acted: 3,
            dismissed: 1,
            ignored: 0,
            undecided: 1,
        },
        minutes_to_action: Some(90),
        fixes: sentinel::learn::Fixes { gone: 2, unchanged: 1, ..Default::default() },
        probes: Vec::new(),
        regrades: sentinel::learn::Regrades::default(),
        opinions: sentinel::learn::Opinions::default(),
    };
    let stored = serde_json::to_value(&scorecard).unwrap();
    pool.write(async move |connection| {
        database::queries::sentinel_learning::set_scorecard(connection, &stored).await
    })
    .await
    .unwrap();
}

fn f64_histogram_points(
    exported: &opentelemetry_sdk::metrics::data::ResourceMetrics,
    name: &str,
) -> Vec<HistogramPoint> {
    exported
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| metric.name() == name)
        .flat_map(|metric| {
            let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
            ) = metric.data()
            else {
                panic!("{name} must be an f64 histogram");
            };
            histogram
                .data_points()
                .map(|point| HistogramPoint {
                    attrs: attrs_map(point.attributes()),
                    count: point.count(),
                    sum: point.sum(),
                    bounds: point.bounds().collect(),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn bt(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}

async fn start_failing_github_api() -> (String, tokio::task::JoinHandle<()>) {
    let router = axum::Router::new().fallback(|| async {
        (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "simulated github outage")
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (format!("http://{address}"), handle)
}

#[tokio::test]
async fn in_memory_exporter_sees_all_domain_instruments_from_queued_to_done() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();
    let pool_options = database_runtime::PoolOptions::new(
        "metrics-test",
        std::num::NonZeroU16::new(4).unwrap(),
        wait,
    );
    let (runtime_db, closer) =
        database_runtime::Database::build(test_database.database_url(), pool_options);
    let cipher = std::sync::Arc::new(seal::testing::cipher());

    let slug = database::types::ProjectSlug::try_from("garimpo").unwrap();
    let owner = database::types::GithubLogin::try_from("lorenzolfm").unwrap();
    let repo = database::types::GithubRepoName::try_from("garimpo").unwrap();
    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: slug.clone(),
                github_owner: owner,
                github_repo: repo,
                github_repo_id: database::types::PositiveBigint::try_from(REPO_ID).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                    .unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors: database::types::ci::TrustedAuthors::parse(vec![
                        "lorenzolfm".to_owned(),
                    ])
                    .unwrap(),
                    allow_forks: false,
                },
                default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let issued = features::ci_workers::create_pairing_token(
        &pool,
        &database::types::ci::Labels::empty(),
        &database::types::ci::CodeRule::AnyRun,
        None,
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_secs(
            600,
        ))
        .unwrap(),
    )
    .await
    .unwrap();
    let worker_name = database::types::WorkerName::try_from("homelab-2").unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } =
        features::ci_workers::pair_worker(
            &pool,
            issued.token.as_str(),
            worker_name.clone(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(8).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(16_384).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(50_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: true },
                false,
                false,
            ),
            database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            database::types::ci::MaxConcurrency::try_new(2).unwrap(),
            true,
        )
        .await
        .unwrap()
    else {
        panic!("worker pairing must succeed");
    };

    let secret: features::github::WebhookSecret = WEBHOOK_SECRET.parse().unwrap();
    let trusted = features::github::TrustedSenders::default_owner();
    let pr_payload = serde_json::json!({
        "action": "opened",
        "number": 42,
        "sender": { "login": "lorenzolfm" },
        "repository": {
            "id": REPO_ID,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "pull_request": {
            "number": 42,
            "draft": false,
            "user": { "login": "lorenzolfm" },
            "head": {
                "sha": HEAD_SHA,
                "repo": {
                    "id": REPO_ID,
                    "fork": false,
                    "owner": { "login": "lorenzolfm" }
                }
            },
            "base": {
                "ref": "main",
                "sha": BASE_SHA,
                "repo": {
                    "id": REPO_ID,
                    "owner": { "login": "lorenzolfm" }
                }
            }
        }
    });
    let pr_bytes = serde_json::to_vec(&pr_payload).unwrap();
    let pr_sig = sign_webhook(WEBHOOK_SECRET, &pr_bytes);

    let accepted = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some(DELIVERY_ID),
        Some("pull_request"),
        Some(&pr_sig),
        &pr_bytes,
    )
    .await
    .unwrap();
    let features::github::IngestWebhookOutcome::Accepted(accepted) = accepted else {
        panic!("expected accepted webhook, got {accepted:?}");
    };
    let duplicate = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some(DELIVERY_ID),
        Some("pull_request"),
        Some(&pr_sig),
        &pr_bytes,
    )
    .await
    .unwrap();
    assert!(matches!(duplicate, features::github::IngestWebhookOutcome::Duplicate { .. }));
    let deduplicated = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("delivery-metrics-dedup"),
        Some("pull_request"),
        Some(&pr_sig),
        &pr_bytes,
    )
    .await
    .unwrap();
    assert_eq!(
        deduplicated,
        features::github::IngestWebhookOutcome::Deduplicated {
            delivery_id: "delivery-metrics-dedup".to_owned(),
            run_id: accepted.run_id,
        }
    );
    let bad_sig = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("delivery-bad-sig"),
        Some("pull_request"),
        Some("sha256=deadbeef"),
        &pr_bytes,
    )
    .await
    .unwrap();
    assert!(matches!(bad_sig, features::github::IngestWebhookOutcome::InvalidSignature(_)));

    let github = std::sync::Arc::new(OneMissed {
        delivered_at: pool.now().get(),
        payload: pr_bytes.clone(),
    });
    let mut sweeper = features::webhook_recovery::Sweeper::new(
        pool.clone(),
        github,
        std::sync::Arc::new(trusted.clone()),
    );
    for recovered in [1, 0] {
        assert_eq!(sweeper.sweep().await.unwrap().recovered, recovered);
    }

    let refused = features::sentinel::SweepSummary {
        findings_observed: 4,
        probe_failures: 2,
        failed_probes: Vec::new(),
        tally: sentinel::triage::Tally::default(),
        refusals: std::collections::BTreeMap::from([("hour", 3)]),
        slow: false,
        actions: Vec::new(),
    };
    for (trigger, outcome) in [
        (features::sentinel::Trigger::Schedule, Ok(refused)),
        (features::sentinel::Trigger::Person, Err(features::sentinel::SweepError::Paused)),
    ] {
        features::metrics::record_sentinel_sweep(trigger, &outcome);
    }

    store_scorecard(&pool).await;
    let mut gauges = features::metrics::DomainGauges::new();
    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let while_queued = latest_resource_metrics(&meters, &exporter);
    assert_sentinel_metrics(&while_queued);
    let queued_jobs = u64_gauge_points(&while_queued, features::metrics::JOBS);
    assert_eq!(
        queued_jobs,
        vec![(
            bt(&[
                (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
                (features::metrics::ATTR_CHECK_NAME, features::github::DEFAULT_JOB_NAME),
                (features::metrics::ATTR_JOB_STATE, "queued"),
            ]),
            1,
        )]
    );

    let (api_url, api_server) = start_failing_github_api().await;
    let github_client = std::sync::Arc::new(
        garimpo::github::Client::new(
            database::types::PositiveBigint::try_from(i64::try_from(APP_ID).unwrap()).unwrap(),
            test_private_key(),
            api_url.parse().unwrap(),
            DETAILS_BASE.parse().unwrap(),
            None,
        )
        .unwrap(),
    );
    let outbox_ctx = garimpo::outbox::Context {
        database: runtime_db.clone(),
        github: Some(github_client),
        sentinel: None,
        notifications: None,
    };
    let msg_id = database::queries::outbox::MessageId::try_from(1).unwrap();
    let check_run_err = Box::pin(database::within(
        database::Budget::of(2),
        features::github::ReportCheckRun::handle(
            outbox_ctx,
            msg_id,
            features::github::ReportCheckRun::queued(accepted.job_id),
        ),
    ))
    .await;
    assert!(check_run_err.is_err(), "failing mock GitHub API must fail ReportCheckRun");
    api_server.abort();

    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();
    let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased, .. } =
        features::ci_runs::lease_job(&pool, std::sync::Arc::clone(&cipher), worker.id, lease_ttl)
            .await
            .unwrap()
    else {
        panic!("expected worker to lease the queued job");
    };
    let renewed = features::ci_runs::renew_lease(
        &pool,
        worker.id,
        leased.job.id,
        leased.lease_id,
        lease_ttl,
        true,
    )
    .await
    .unwrap();
    assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));

    let completed = features::ci_runs::complete_job(
        &pool,
        worker.id,
        leased.job.id,
        leased.lease_id,
        &database::queries::ci_runs::JobCompletion::Succeeded { summary_markdown: None },
        None,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(completed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let second_run = features::ci_runs::trigger_run(
        &pool,
        &database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::default(),
            },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(HEAD_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![database::queries::ci_runs::NewJobSpec {
                name: database::types::JobName::try_from("clippy").unwrap(),
                kind: database::types::JobKind::Step,
                depends_on: database::types::ci::JobDependencies::parse(
                    Vec::new(),
                    &database::types::JobName::try_from("clippy").unwrap(),
                )
                .unwrap(),
                required_arch: database::types::WorkerArch::X86_64,
                required_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()])
                    .unwrap(),
                spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
                max_attempts: database::types::ci::MaxAttempts::try_new(1).unwrap(),
                matrix: None,
                reuse_key: None,
            }],
        },
    )
    .await
    .unwrap();
    let database::queries::ci_runs::CreateRunOutcome::Created(second_run) = second_run else {
        panic!("second run must be created");
    };
    let cancel_outcome = features::ci_runs::cancel_run(
        &pool,
        second_run.run.id,
        database::types::RunCancelReason::UserRequested,
    )
    .await
    .unwrap();
    assert!(matches!(cancel_outcome, database::queries::ci_runs::CancelRunOutcome::Cancelled(_)));

    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let snapshot = latest_resource_metrics(&meters, &exporter);

    let jobs_gauge: std::collections::BTreeMap<_, _> =
        u64_gauge_points(&snapshot, features::metrics::JOBS).into_iter().collect();
    assert_eq!(
        jobs_gauge.get(&bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_CHECK_NAME, features::github::DEFAULT_JOB_NAME),
            (features::metrics::ATTR_JOB_STATE, "queued"),
        ])),
        Some(&0)
    );
    assert_eq!(
        jobs_gauge.get(&bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_CHECK_NAME, features::github::DEFAULT_JOB_NAME),
            (features::metrics::ATTR_JOB_STATE, "succeeded"),
        ])),
        Some(&1)
    );
    assert_eq!(
        jobs_gauge.get(&bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_CHECK_NAME, "clippy"),
            (features::metrics::ATTR_JOB_STATE, "cancelled"),
        ])),
        Some(&1)
    );

    let workers_gauge: std::collections::BTreeMap<_, _> =
        u64_gauge_points(&snapshot, features::metrics::WORKERS).into_iter().collect();
    assert_eq!(
        workers_gauge,
        std::collections::BTreeMap::from([
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "online")]), 1),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "gated")]), 0),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "offline")]), 0),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "draining")]), 0),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "revoked")]), 0),
        ])
    );

    let overdue_gauge = u64_gauge_points(&snapshot, features::metrics::JOBS_LEASES_OVERDUE);
    assert_eq!(overdue_gauge, vec![(bt(&[]), 0)]);

    let completed_counts: std::collections::BTreeMap<_, _> =
        u64_counter_points(&snapshot, features::metrics::JOBS_COMPLETED).into_iter().collect();
    assert_eq!(
        completed_counts.get(&bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_CHECK_NAME, features::github::DEFAULT_JOB_NAME),
            (features::metrics::ATTR_JOB_STATE, "succeeded"),
            (features::metrics::ATTR_WORKER_NAME, "homelab-2"),
        ])),
        Some(&1)
    );
    assert_eq!(
        completed_counts.get(&bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_CHECK_NAME, "clippy"),
            (features::metrics::ATTR_JOB_STATE, "cancelled"),
        ])),
        Some(&1)
    );

    let queue_wait = f64_histogram_points(&snapshot, features::metrics::JOB_QUEUE_WAIT);
    assert_eq!(queue_wait.len(), 1);
    assert_eq!(
        queue_wait[0].attrs,
        bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_CHECK_NAME, features::github::DEFAULT_JOB_NAME),
            (features::metrics::ATTR_WORKER_NAME, "homelab-2"),
        ])
    );
    assert_eq!(queue_wait[0].count, 1);
    assert!(queue_wait[0].sum >= 0.0);
    assert_eq!(queue_wait[0].bounds, features::metrics::QUEUE_WAIT_BUCKETS);

    let run_duration = f64_histogram_points(&snapshot, features::metrics::JOB_RUN_DURATION);
    assert_eq!(run_duration.len(), 1);
    assert_eq!(
        run_duration[0].attrs,
        bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_CHECK_NAME, features::github::DEFAULT_JOB_NAME),
            (features::metrics::ATTR_JOB_STATE, "succeeded"),
            (features::metrics::ATTR_WORKER_NAME, "homelab-2"),
        ])
    );
    assert_eq!(run_duration[0].count, 1);
    assert!(run_duration[0].sum >= 0.0);
    assert_eq!(run_duration[0].bounds, features::metrics::JOB_RUN_DURATION_BUCKETS);

    let webhook_counts: std::collections::BTreeMap<_, _> =
        u64_counter_points(&snapshot, features::metrics::GITHUB_WEBHOOKS).into_iter().collect();
    assert_eq!(
        webhook_counts.get(&bt(&[
            (features::metrics::ATTR_WEBHOOK_RESULT, "accepted"),
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
        ])),
        Some(&1)
    );
    assert_eq!(
        webhook_counts.get(&bt(&[
            (features::metrics::ATTR_WEBHOOK_RESULT, "deduplicated"),
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
        ])),
        Some(&2)
    );
    assert_eq!(
        u64_counter_points(&snapshot, features::metrics::GITHUB_WEBHOOKS_RECOVERED),
        [(
            bt(&[
                (features::metrics::ATTR_WEBHOOK_RESULT, "deduplicated"),
                (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            ]),
            1
        )]
    );
    assert_eq!(
        webhook_counts.get(&bt(&[(features::metrics::ATTR_WEBHOOK_RESULT, "duplicate")])),
        Some(&1)
    );
    assert_eq!(
        webhook_counts.get(&bt(&[(features::metrics::ATTR_WEBHOOK_RESULT, "invalid_signature")])),
        Some(&1)
    );

    let check_run_failures: std::collections::BTreeMap<_, _> =
        u64_counter_points(&snapshot, features::metrics::GITHUB_CHECK_RUN_FAILURES)
            .into_iter()
            .collect();
    assert_eq!(
        check_run_failures,
        std::collections::BTreeMap::from([(
            bt(&[
                (features::metrics::ATTR_CHECK_RUN_STAGE, "queued"),
                (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
                (features::metrics::ATTR_CHECK_NAME, features::github::DEFAULT_JOB_NAME),
            ]),
            1,
        )])
    );

    let allowed_keys = std::collections::BTreeSet::from([
        features::metrics::ATTR_PROJECT_SLUG,
        features::metrics::ATTR_CHECK_NAME,
        features::metrics::ATTR_WORKER_NAME,
        features::metrics::ATTR_JOB_STATE,
        features::metrics::ATTR_WORKER_STATUS,
        features::metrics::ATTR_WEBHOOK_RESULT,
        features::metrics::ATTR_CHECK_RUN_STAGE,
    ]);
    let domain_names = std::collections::BTreeSet::from([
        features::metrics::JOBS,
        features::metrics::JOBS_LEASES_OVERDUE,
        features::metrics::WORKERS,
        features::metrics::JOBS_COMPLETED,
        features::metrics::JOB_QUEUE_WAIT,
        features::metrics::JOB_RUN_DURATION,
        features::metrics::GITHUB_WEBHOOKS,
        features::metrics::GITHUB_WEBHOOKS_RECOVERED,
        features::metrics::GITHUB_CHECK_RUN_FAILURES,
    ]);
    let mut seen_names = std::collections::BTreeSet::new();
    for metric in snapshot
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| domain_names.contains(metric.name()))
    {
        seen_names.insert(metric.name().to_owned());
        let check_attrs = |attributes: std::collections::BTreeMap<String, String>| {
            for (key, value) in attributes {
                assert!(
                    allowed_keys.contains(key.as_str()),
                    "{}: unexpected attribute key {key}={value}",
                    metric.name()
                );
                for forbidden in [HEAD_SHA, BASE_SHA, DELIVERY_ID, "42"] {
                    assert!(
                        !value.contains(forbidden),
                        "{}: high-cardinality value {value} leaked in {key}",
                        metric.name()
                    );
                }
            }
        };
        match metric.data() {
            opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
                opentelemetry_sdk::metrics::data::MetricData::Gauge(gauge),
            ) => {
                for point in gauge.data_points() {
                    check_attrs(attrs_map(point.attributes()));
                }
            },
            opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
                opentelemetry_sdk::metrics::data::MetricData::Sum(sum),
            ) => {
                for point in sum.data_points() {
                    check_attrs(attrs_map(point.attributes()));
                }
            },
            opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                opentelemetry_sdk::metrics::data::MetricData::Histogram(histogram),
            ) => {
                for point in histogram.data_points() {
                    check_attrs(attrs_map(point.attributes()));
                }
            },
            other => panic!("{}: unexpected metric data {other:?}", metric.name()),
        }
    }
    let expected_names: std::collections::BTreeSet<String> =
        domain_names.into_iter().map(str::to_owned).collect();
    assert_eq!(seen_names, expected_names);

    closer.close();
}

#[tokio::test]
async fn in_memory_exporter_records_failed_timed_out_worker_lost_and_preempted_states() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();
    let cipher = std::sync::Arc::new(seal::testing::cipher());

    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from("elo").unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from("elo").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(REPO_ID + 1).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                    .unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors: database::types::ci::TrustedAuthors::parse(vec![
                        "lorenzolfm".to_owned(),
                    ])
                    .unwrap(),
                    allow_forks: false,
                },
                default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let issued = features::ci_workers::create_pairing_token(
        &pool,
        &database::types::ci::Labels::empty(),
        &database::types::ci::CodeRule::AnyRun,
        None,
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_secs(
            600,
        ))
        .unwrap(),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } =
        features::ci_workers::pair_worker(
            &pool,
            issued.token.as_str(),
            database::types::WorkerName::try_from("worker-alpha").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8_192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(20_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: false },
                false,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            true,
        )
        .await
        .unwrap()
    else {
        panic!("worker pairing must succeed");
    };

    let make_job = |name: &str, kind: database::types::JobKind| {
        let parsed = database::types::JobName::try_from(name).unwrap();
        let depends_on = database::types::ci::JobDependencies::parse(Vec::new(), &parsed).unwrap();
        database::queries::ci_runs::NewJobSpec {
            name: parsed,
            kind,
            depends_on,
            required_arch: database::types::WorkerArch::X86_64,
            required_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            spec_json: database::types::ci::JobSpecJson::parse_str("{}").unwrap(),
            max_attempts: database::types::ci::MaxAttempts::try_new(1).unwrap(),
            matrix: None,
            reuse_key: None,
        }
    };
    let created = features::ci_runs::trigger_run(
        &pool,
        &database::queries::ci_runs::CreateRunInput {
            project_id: project.id,
            trigger: database::queries::ci_runs::RunTrigger::Manual {
                base_sha: None,
                inputs: database::types::ci::RunInputs::default(),
            },
            ref_name: database::types::GitRefName::try_from("refs/heads/main").unwrap(),
            head_sha: database::types::Commit::try_from(HEAD_SHA).unwrap(),
            actor: database::types::GithubActor::try_from("lorenzolfm").unwrap(),
            jobs: vec![
                make_job("unit", database::types::JobKind::Step),
                make_job("slow-check", database::types::JobKind::Step),
                make_job("unlucky", database::types::JobKind::Step),
                make_job("lost-check", database::types::JobKind::Mutation),
            ],
        },
    )
    .await
    .unwrap();
    assert!(matches!(created, database::queries::ci_runs::CreateRunOutcome::Created(_)));

    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();
    let mut leased_jobs = Vec::new();
    for _ in 0..4 {
        let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased, .. } =
            features::ci_runs::lease_job(
                &pool,
                std::sync::Arc::clone(&cipher),
                worker.id,
                lease_ttl,
            )
            .await
            .unwrap()
        else {
            panic!("expected job lease");
        };
        let renewed = features::ci_runs::renew_lease(
            &pool,
            worker.id,
            leased.job.id,
            leased.lease_id,
            lease_ttl,
            true,
        )
        .await
        .unwrap();
        assert!(matches!(renewed, database::queries::ci_runs::RenewLeaseOutcome::Renewed { .. }));
        leased_jobs.push(leased);
    }

    let failed = features::ci_runs::complete_job(
        &pool,
        worker.id,
        leased_jobs[0].job.id,
        leased_jobs[0].lease_id,
        &database::queries::ci_runs::JobCompletion::Failed {
            exit_code: std::num::NonZeroI32::new(1),
            summary_markdown: Some("error: test failed".try_into().unwrap()),
        },
        None,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(failed, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let timed_out = features::ci_runs::complete_job(
        &pool,
        worker.id,
        leased_jobs[1].job.id,
        leased_jobs[1].lease_id,
        &database::queries::ci_runs::JobCompletion::TimedOut { summary_markdown: None },
        None,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(timed_out, database::queries::ci_runs::CompleteJobOutcome::Completed { .. }));

    let retried = features::ci_runs::complete_job(
        &pool,
        worker.id,
        leased_jobs[2].job.id,
        leased_jobs[2].lease_id,
        &database::queries::ci_runs::JobCompletion::InfraFailed { summary_markdown: None },
        None,
        None,
    )
    .await
    .unwrap();
    assert!(matches!(retried, database::queries::ci_runs::CompleteJobOutcome::Requeued { .. }));

    let revoked = features::ci_workers::revoke_worker(&pool, worker.id).await.unwrap();
    assert!(matches!(revoked, database::queries::ci_workers::RevokeWorkerOutcome::Revoked(_)));

    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(&format!(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version,
               created_at, started_at, updated_at
             ) VALUES (
               '01950000-0000-7000-8000-000000000106', {}, 'schedule', 'refs/heads/main',
               '{HEAD_SHA}', 'lorenzolfm', 'running', 1,
               now() - interval '2 minutes', now() - interval '2 minutes', now()
             );
             INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
               summary_json, created_at, started_at, stopping_at, updated_at
             ) VALUES (
               '01950000-0000-7000-8000-000000000107',
               (SELECT id FROM runs WHERE public_id = '01950000-0000-7000-8000-000000000106'),
               'fuzz-nightly', 'fuzz', '{{}}', 'x86_64', '{{}}', '{{}}',
               'stopping', 1, 1, {}, 1, now() - interval '60 seconds', '{{}}',
               now() - interval '2 minutes', now() - interval '90 seconds',
               now() - interval '60 seconds', now()
             );",
            *project.id, *worker.id
        ))
        .await
        .unwrap();

    let tick = features::batch::tick_batch_scheduler(&pool).await.unwrap();
    assert_eq!(tick.preempted, 1);

    let mut gauges = features::metrics::DomainGauges::new();
    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let snapshot = latest_resource_metrics(&meters, &exporter);

    let overdue_gauge = u64_gauge_points(&snapshot, features::metrics::JOBS_LEASES_OVERDUE);
    assert_eq!(overdue_gauge, vec![(bt(&[]), 0)]);

    let completed_counts: std::collections::BTreeMap<_, _> =
        u64_counter_points(&snapshot, features::metrics::JOBS_COMPLETED).into_iter().collect();
    for (check_name, state, cause) in [
        (leased_jobs[0].job.name.as_str(), "failed", "code"),
        (leased_jobs[1].job.name.as_str(), "timed_out", "timeout"),
        (leased_jobs[3].job.name.as_str(), "worker_lost", "infrastructure"),
        ("fuzz-nightly", "preempted", "infrastructure"),
    ] {
        assert_eq!(
            completed_counts.get(&bt(&[
                (features::metrics::ATTR_PROJECT_SLUG, "elo"),
                (features::metrics::ATTR_CHECK_NAME, check_name),
                (features::metrics::ATTR_JOB_STATE, state),
                (features::metrics::ATTR_FAILURE_CAUSE, cause),
                (features::metrics::ATTR_WORKER_NAME, "worker-alpha"),
            ])),
            Some(&1),
            "missing completed count for {check_name} in {state}: {completed_counts:?}"
        );
    }
    assert_eq!(
        completed_counts.get(&bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "elo"),
            (features::metrics::ATTR_CHECK_NAME, leased_jobs[2].job.name.as_str()),
            (features::metrics::ATTR_JOB_STATE, "worker_lost"),
            (features::metrics::ATTR_FAILURE_CAUSE, "infrastructure"),
            (features::metrics::ATTR_JOB_RETRIED, "automatic"),
            (features::metrics::ATTR_WORKER_NAME, "worker-alpha"),
        ])),
        Some(&1),
        "{completed_counts:?}"
    );

    let durations: std::collections::BTreeMap<_, _> =
        f64_histogram_points(&snapshot, features::metrics::JOB_RUN_DURATION)
            .into_iter()
            .map(|point| (point.attrs, point.count))
            .collect();
    assert_eq!(durations.len(), 4, "{durations:?}");
    for count in durations.values() {
        assert_eq!(*count, 1);
    }

    let workers_gauge: std::collections::BTreeMap<_, _> =
        u64_gauge_points(&snapshot, features::metrics::WORKERS).into_iter().collect();
    assert_eq!(
        workers_gauge,
        std::collections::BTreeMap::from([
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "online")]), 0),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "gated")]), 0),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "offline")]), 0),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "draining")]), 0),
            (bt(&[(features::metrics::ATTR_WORKER_STATUS, "revoked")]), 1),
        ])
    );
}

#[tokio::test]
async fn dag_child_queue_wait_excludes_upstream_runtime() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();
    let cipher = std::sync::Arc::new(seal::testing::cipher());

    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from("dag-proj").unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from("dag-proj").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(REPO_ID + 2).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                    .unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors: database::types::ci::TrustedAuthors::parse(vec![
                        "lorenzolfm".to_owned(),
                    ])
                    .unwrap(),
                    allow_forks: false,
                },
                default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let issued = features::ci_workers::create_pairing_token(
        &pool,
        &database::types::ci::Labels::empty(),
        &database::types::ci::CodeRule::AnyRun,
        None,
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_secs(
            600,
        ))
        .unwrap(),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } =
        features::ci_workers::pair_worker(
            &pool,
            issued.token.as_str(),
            database::types::WorkerName::try_from("dag-worker").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8_192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(20_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: false },
                false,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
            database::types::ci::MaxConcurrency::try_new(2).unwrap(),
            true,
        )
        .await
        .unwrap()
    else {
        panic!("worker pairing must succeed");
    };

    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(&format!(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version,
               created_at, started_at, updated_at
             ) VALUES (
               '01950000-0000-7000-8000-000000000301', {}, 'manual', 'refs/heads/main',
               '{HEAD_SHA}', 'lorenzolfm', 'running', 1,
               now() - interval '10 minutes', now() - interval '10 minutes', now()
             );
             INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, worker_id, lease_id, exit_code,
               summary_json, created_at, started_at, finished_at, updated_at
             ) VALUES (
               '01950000-0000-7000-8000-000000000302',
               (SELECT id FROM runs WHERE public_id = '01950000-0000-7000-8000-000000000301'),
               'build', 'step', '{{}}', 'x86_64', '{{nix}}', '{{}}',
               'succeeded', 1, 1, {}, 1, 0, '{{}}',
               now() - interval '10 minutes', now() - interval '10 minutes',
               now() - interval '2 seconds', now() - interval '2 seconds'
             );
             INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, lease_id, summary_json,
               created_at, updated_at
             ) VALUES (
               '01950000-0000-7000-8000-000000000303',
               (SELECT id FROM runs WHERE public_id = '01950000-0000-7000-8000-000000000301'),
               'deploy', 'step', '{{build}}', 'x86_64', '{{nix}}', '{{}}',
               'queued', 0, 1, 0, '{{}}',
               now() - interval '10 minutes', now() - interval '10 minutes'
             );",
            *project.id, *worker.id
        ))
        .await
        .unwrap();

    let lease_ttl =
        database::queries::ci_runs::LeaseTtl::try_new(std::time::Duration::from_secs(60)).unwrap();
    let features::ci_runs::LeaseAssignmentOutcome::Assigned { leased, .. } =
        features::ci_runs::lease_job(&pool, std::sync::Arc::clone(&cipher), worker.id, lease_ttl)
            .await
            .unwrap()
    else {
        panic!("expected worker to lease the ready DAG child job");
    };
    assert_eq!(leased.job.name.as_str(), "deploy");

    let snapshot = latest_resource_metrics(&meters, &exporter);
    let queue_wait = f64_histogram_points(&snapshot, features::metrics::JOB_QUEUE_WAIT);
    assert_eq!(queue_wait.len(), 1);
    assert_eq!(queue_wait[0].count, 1);
    assert!(
        queue_wait[0].sum < 60.0,
        "DAG child queue wait must exclude upstream 10-minute build runtime, got {}s",
        queue_wait[0].sum
    );
}

type BTreeMap<K, V> = std::collections::BTreeMap<K, V>;
type WarnEvent = (String, BTreeMap<String, String>);

#[derive(Clone, Default)]
struct WarnCapture(std::sync::Arc<std::sync::Mutex<Vec<WarnEvent>>>);

struct EventFields {
    message: Option<String>,
    fields: BTreeMap<String, String>,
}

impl tracing::field::Visit for EventFields {
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.fields.insert(field.name().to_owned(), value.to_string());
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.fields.insert(field.name().to_owned(), value.to_string());
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_owned());
        } else {
            self.fields.insert(field.name().to_owned(), value.to_owned());
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = Some(format!("{value:?}"));
        } else {
            self.fields.insert(field.name().to_owned(), format!("{value:?}"));
        }
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for WarnCapture {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if *event.metadata().level() != tracing::Level::WARN {
            return;
        }
        let mut visitor = EventFields { message: None, fields: BTreeMap::new() };
        event.record(&mut visitor);
        if let Some(message) = visitor.message {
            self.0.lock().unwrap().push((message, visitor.fields));
        }
    }
}

impl WarnCapture {
    fn install() -> (Self, tracing::subscriber::DefaultGuard) {
        use tracing_subscriber::layer::SubscriberExt as _;
        let capture = Self::default();
        let subscriber = tracing_subscriber::registry().with(capture.clone());
        (capture, tracing::subscriber::set_default(subscriber))
    }

    fn take(&self) -> Vec<WarnEvent> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

#[tokio::test]
async fn overdue_job_leases_past_a_minute_record_gauge_and_warn_in_logs() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();

    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from("overdue-proj").unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from("overdue-proj").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(REPO_ID + 3).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                    .unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::AnyAuthor,
                default_labels: database::types::ci::Labels::empty(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let issued = features::ci_workers::create_pairing_token(
        &pool,
        &database::types::ci::Labels::empty(),
        &database::types::ci::CodeRule::AnyRun,
        None,
        database::queries::ci_workers::PairingTokenTtl::try_new(std::time::Duration::from_secs(
            600,
        ))
        .unwrap(),
    )
    .await
    .unwrap();
    let features::ci_workers::PairOutcome::Paired { worker, .. } =
        features::ci_workers::pair_worker(
            &pool,
            issued.token.as_str(),
            database::types::WorkerName::try_from("overdue-worker").unwrap(),
            database::types::ci::WorkerTarget::X86_64Linux,
            database::queries::ci_workers::WorkerHardware {
                cpu_cores: database::types::PositiveInteger::try_from(4).unwrap(),
                memory_mib: database::types::PositiveInteger::try_from(8_192).unwrap(),
                disk_free_mib: database::types::NonNegativeBigint::try_from(20_000).unwrap(),
            },
            database::types::ci::WorkerCapabilities::new(
                database::types::ci::NixCapability::Available { eval_jobs: false },
                false,
                false,
            )
            .with_fuzz(true),
            database::types::ci::Labels::empty(),
            database::types::ci::MaxConcurrency::try_new(4).unwrap(),
            true,
        )
        .await
        .unwrap()
    else {
        panic!("worker pairing must succeed");
    };

    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);
    client
        .batch_execute(&format!(
            "INSERT INTO runs (
               public_id, project_id, trigger_event, ref_name, head_sha, actor, state, version,
               created_at, started_at, updated_at
             ) VALUES (
               '01950000-0000-7000-8000-000000000401', {}, 'manual', 'refs/heads/main',
               '{HEAD_SHA}', 'lorenzolfm', 'running', 1,
               now() - interval '10 minutes', now() - interval '10 minutes', now()
             );
             INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
               summary_json, created_at, started_at, updated_at
             ) VALUES (
               '01950000-0000-7000-8000-000000000402',
               (SELECT id FROM runs WHERE public_id = '01950000-0000-7000-8000-000000000401'),
               'recent-expired', 'step', '{{}}', 'x86_64', '{{}}', '{{}}',
               'running', 1, 1, {}, 1, now() - interval '30 seconds', '{{}}',
               now() - interval '10 minutes', now() - interval '5 minutes', now()
             );",
            *project.id, *worker.id
        ))
        .await
        .unwrap();

    let (warns, _guard) = WarnCapture::install();
    let mut gauges = features::metrics::DomainGauges::new();

    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let under_minute = latest_resource_metrics(&meters, &exporter);
    assert_eq!(
        u64_gauge_points(&under_minute, features::metrics::JOBS_LEASES_OVERDUE),
        vec![(bt(&[]), 0)]
    );
    assert_eq!(warns.take(), Vec::<WarnEvent>::new());

    client
        .batch_execute(&format!(
            "INSERT INTO jobs (
               public_id, run_id, name, kind, depends_on, required_arch, required_labels,
               spec_json, state, attempt, max_attempts, worker_id, lease_id, lease_expires_at,
               summary_json, created_at, started_at, updated_at
             ) VALUES
             (
               '01950000-0000-7000-8000-000000000403',
               (SELECT id FROM runs WHERE public_id = '01950000-0000-7000-8000-000000000401'),
               'overdue-running', 'step', '{{}}', 'x86_64', '{{}}', '{{}}',
               'running', 1, 1, {}, 1, now() - interval '90 seconds', '{{}}',
               now() - interval '10 minutes', now() - interval '5 minutes', now()
             ),
             (
               '01950000-0000-7000-8000-000000000404',
               (SELECT id FROM runs WHERE public_id = '01950000-0000-7000-8000-000000000401'),
               'overdue-leased', 'step', '{{}}', 'x86_64', '{{}}', '{{}}',
               'leased', 1, 2, {}, 1, now() - interval '125 seconds', '{{}}',
               now() - interval '10 minutes', NULL, now()
             );",
            *worker.id, *worker.id
        ))
        .await
        .unwrap();

    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let past_minute = latest_resource_metrics(&meters, &exporter);
    assert_eq!(
        u64_gauge_points(&past_minute, features::metrics::JOBS_LEASES_OVERDUE),
        vec![(bt(&[]), 2)]
    );
    let gauge_warns = warns.take();
    assert_eq!(gauge_warns.len(), 1, "{gauge_warns:?}");
    assert_eq!(gauge_warns[0].0, "job leases are more than a minute past their expiry");
    assert_eq!(gauge_warns[0].1.get("overdue_leases").map(String::as_str), Some("2"));
    let oldest: u64 = gauge_warns[0].1.get("oldest_overdue_seconds").unwrap().parse().unwrap();
    assert!(oldest >= 120, "oldest overdue seconds must be >= 120, got {oldest}");

    let reaped = features::ci_runs::reap_stale(&pool).await.unwrap();
    assert_eq!(reaped.expired_leases, 3);
    let reap_warns = warns.take();
    let late_reap_warns: Vec<_> = reap_warns
        .iter()
        .filter(|(message, _)| message == "reaped job lease more than a minute past its expiry")
        .collect();
    assert_eq!(late_reap_warns.len(), 2, "{reap_warns:?}");
    let mut reaped_overdue: Vec<u64> = late_reap_warns
        .iter()
        .map(|(_, fields)| {
            let run_id: i64 = fields.get("run_id").unwrap().parse().unwrap();
            let job_id: i64 = fields.get("job_id").unwrap().parse().unwrap();
            assert!(run_id > 0);
            assert!(job_id > 0);
            fields.get("overdue_seconds").unwrap().parse().unwrap()
        })
        .collect();
    reaped_overdue.sort_unstable();
    assert!(reaped_overdue[0] >= 85, "{reaped_overdue:?}");
    assert!(reaped_overdue[1] >= 120, "{reaped_overdue:?}");

    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let after_reap = latest_resource_metrics(&meters, &exporter);
    assert_eq!(
        u64_gauge_points(&after_reap, features::metrics::JOBS_LEASES_OVERDUE),
        vec![(bt(&[]), 0)]
    );
    assert_eq!(warns.take(), Vec::<WarnEvent>::new());
}

struct MockPullRequestPages {
    pages: std::sync::Arc<
        std::sync::Mutex<
            std::collections::BTreeMap<
                u16,
                Result<
                    features::pull_request_sync::PullRequestPage,
                    features::pull_request_sync::PullRequestListError,
                >,
            >,
        >,
    >,
    requested_pages: std::sync::Arc<std::sync::Mutex<Vec<u16>>>,
}

impl MockPullRequestPages {
    fn from_pages(
        entries: impl IntoIterator<
            Item = (
                u16,
                Result<
                    features::pull_request_sync::PullRequestPage,
                    features::pull_request_sync::PullRequestListError,
                >,
            ),
        >,
    ) -> Self {
        Self {
            pages: std::sync::Arc::new(std::sync::Mutex::new(entries.into_iter().collect())),
            requested_pages: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }

    fn requested(&self) -> Vec<u16> {
        self.requested_pages.lock().unwrap().clone()
    }
}

impl features::pull_request_sync::PullRequestLister for MockPullRequestPages {
    fn list_pull_requests_page<'a>(
        &'a self,
        _owner: &'a database::types::GithubLogin,
        _repo: &'a database::types::GithubRepoName,
        _installation_id: Option<database::types::PositiveBigint>,
        page: std::num::NonZeroU16,
    ) -> features::pull_request_sync::PullRequestPageFuture<'a> {
        let page_number = page.get();
        self.requested_pages.lock().unwrap().push(page_number);
        let answer = self.pages.lock().unwrap().get(&page_number).cloned().unwrap_or_else(|| {
            Ok(features::pull_request_sync::PullRequestPage {
                pull_requests: Vec::new(),
                has_next: false,
                refreshed_installation_id: None,
            })
        });
        Box::pin(async move { answer })
    }
}

fn pr_record(
    number: i64,
    author: &str,
    state: database::types::PullRequestState,
    github_updated_at: time::OffsetDateTime,
) -> database::queries::pull_requests::PullRequestRecord {
    database::queries::pull_requests::PullRequestRecord {
        number: database::types::PositiveBigint::try_from(number).unwrap(),
        author: database::types::PullRequestAuthor::try_from(author).unwrap(),
        state,
        github_updated_at,
    }
}

fn pr_gauge_map(
    exported: &opentelemetry_sdk::metrics::data::ResourceMetrics,
) -> std::collections::BTreeMap<(String, String, String), u64> {
    u64_gauge_points(exported, features::metrics::GITHUB_PULL_REQUESTS)
        .into_iter()
        .map(|(attrs, value)| {
            (
                (
                    attrs.get(features::metrics::ATTR_PROJECT_SLUG).unwrap().clone(),
                    attrs.get(features::metrics::ATTR_PULL_REQUEST_AUTHOR).unwrap().clone(),
                    attrs.get(features::metrics::ATTR_PULL_REQUEST_STATE).unwrap().clone(),
                ),
                value,
            )
        })
        .collect()
}

fn format_rfc3339(at: time::OffsetDateTime) -> String {
    at.to_offset(time::UtcOffset::UTC)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

fn pr_webhook_bytes(
    repo_id: i64,
    repo_name: &str,
    action: &str,
    number: i64,
    author: &str,
    state: &str,
    merged: bool,
    draft: bool,
    updated_at: time::OffsetDateTime,
) -> Vec<u8> {
    let merged_at = merged.then(|| format_rfc3339(updated_at));
    serde_json::to_vec(&serde_json::json!({
        "action": action,
        "number": number,
        "sender": { "login": author },
        "repository": {
            "id": repo_id,
            "html_url": format!("https://github.com/lorenzolfm/{repo_name}"),
            "clone_url": format!("https://github.com/lorenzolfm/{repo_name}.git")
        },
        "pull_request": {
            "number": number,
            "state": state,
            "merged": merged,
            "merged_at": merged_at,
            "draft": draft,
            "updated_at": format_rfc3339(updated_at),
            "user": { "login": author },
            "head": {
                "sha": HEAD_SHA,
                "repo": {
                    "id": repo_id,
                    "fork": false,
                    "owner": { "login": "lorenzolfm" }
                }
            },
            "base": {
                "ref": "main",
                "sha": BASE_SHA,
                "repo": {
                    "id": repo_id,
                    "owner": { "login": "lorenzolfm" }
                }
            }
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn pull_request_gauge_counts_backfill_webhooks_restart_and_failed_refresh() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();

    let repo_id = 909_518;
    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(_) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from("palheiro").unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from("palheiro").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                    .unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors: database::types::ci::TrustedAuthors::parse(vec![
                        "lorenzolfm".to_owned(),
                    ])
                    .unwrap(),
                    allow_forks: false,
                },
                default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let mut gauges = features::metrics::DomainGauges::new();
    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let before_backfill = latest_resource_metrics(&meters, &exporter);
    assert!(pr_gauge_map(&before_backfill).is_empty());

    let base_time = pool.now().get() - time::Duration::hours(2);
    let mut page1 = Vec::new();
    for number in 1..=53 {
        page1.push(pr_record(
            number,
            "example-bot[bot]",
            database::types::PullRequestState::Open,
            base_time + time::Duration::seconds(number),
        ));
    }
    for offset in 0..20 {
        let number = 54 + offset;
        page1.push(pr_record(
            number,
            "example-bot[bot]",
            database::types::PullRequestState::Merged,
            base_time + time::Duration::seconds(number),
        ));
    }
    let mut page2 = vec![
        pr_record(53, "example-bot[bot]", database::types::PullRequestState::Closed, base_time),
        pr_record(
            100,
            "lorenzolfm",
            database::types::PullRequestState::Open,
            base_time - time::Duration::minutes(10),
        ),
        pr_record(
            101,
            "ghost",
            database::types::PullRequestState::Closed,
            base_time - time::Duration::minutes(20),
        ),
    ];
    for offset in 0..11 {
        page2.push(pr_record(
            102 + offset,
            "lorenzolfm",
            database::types::PullRequestState::Merged,
            base_time - time::Duration::minutes(30 + offset),
        ));
    }
    let backfill_github = MockPullRequestPages::from_pages([
        (
            1,
            Ok(features::pull_request_sync::PullRequestPage {
                pull_requests: page1,
                has_next: true,
                refreshed_installation_id: None,
            }),
        ),
        (
            2,
            Ok(features::pull_request_sync::PullRequestPage {
                pull_requests: page2,
                has_next: false,
                refreshed_installation_id: None,
            }),
        ),
    ]);

    let summary =
        features::pull_request_sync::sync_due_projects(&pool, &backfill_github).await.unwrap();
    assert_eq!(summary.projects_synced, 1);
    assert_eq!(summary.projects_failed, 0);
    assert_eq!(summary.pages_fetched, 2);
    assert_eq!(summary.pull_requests_upserted, 86);
    assert_eq!(backfill_github.requested(), vec![1, 2]);

    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let after_backfill = latest_resource_metrics(&meters, &exporter);
    let key =
        |author: &str, state: &str| ("palheiro".to_owned(), author.to_owned(), state.to_owned());
    let expected_initial = std::collections::BTreeMap::from([
        (key("ghost", "open"), 0),
        (key("ghost", "merged"), 0),
        (key("ghost", "closed"), 1),
        (key("example-bot[bot]", "open"), 53),
        (key("example-bot[bot]", "merged"), 20),
        (key("example-bot[bot]", "closed"), 0),
        (key("lorenzolfm", "open"), 1),
        (key("lorenzolfm", "merged"), 11),
        (key("lorenzolfm", "closed"), 0),
    ]);
    assert_eq!(pr_gauge_map(&after_backfill), expected_initial);

    let secret: features::github::WebhookSecret = WEBHOOK_SECRET.parse().unwrap();
    let trusted = features::github::TrustedSenders::default_owner();
    let t_open = base_time + time::Duration::minutes(10);
    let draft_open_bytes = pr_webhook_bytes(
        repo_id,
        "palheiro",
        "opened",
        200,
        "example-bot[bot]",
        "open",
        false,
        true,
        t_open,
    );
    let outcome = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("pr-metric-draft-open"),
        Some("pull_request"),
        Some(&sign_webhook(WEBHOOK_SECRET, &draft_open_bytes)),
        &draft_open_bytes,
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::github::IngestWebhookOutcome::Ignored { .. }));

    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let after_draft_open = pr_gauge_map(&latest_resource_metrics(&meters, &exporter));
    assert_eq!(after_draft_open.get(&key("example-bot[bot]", "open")), Some(&54));

    let t_merge = t_open + time::Duration::minutes(1);
    let merge_bytes = pr_webhook_bytes(
        repo_id,
        "palheiro",
        "closed",
        200,
        "example-bot[bot]",
        "closed",
        true,
        false,
        t_merge,
    );
    let outcome = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("pr-metric-merge"),
        Some("pull_request"),
        Some(&sign_webhook(WEBHOOK_SECRET, &merge_bytes)),
        &merge_bytes,
    )
    .await
    .unwrap();
    assert!(matches!(outcome, features::github::IngestWebhookOutcome::Ignored { .. }));

    let stale_open_bytes = pr_webhook_bytes(
        repo_id,
        "palheiro",
        "opened",
        200,
        "example-bot[bot]",
        "open",
        false,
        true,
        t_open,
    );
    let _ = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("pr-metric-stale-open"),
        Some("pull_request"),
        Some(&sign_webhook(WEBHOOK_SECRET, &stale_open_bytes)),
        &stale_open_bytes,
    )
    .await
    .unwrap();

    let close_unmerged_bytes = pr_webhook_bytes(
        repo_id,
        "palheiro",
        "closed",
        201,
        "example-bot[bot]",
        "closed",
        false,
        false,
        t_merge + time::Duration::seconds(30),
    );
    let _ = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("pr-metric-close-unmerged"),
        Some("pull_request"),
        Some(&sign_webhook(WEBHOOK_SECRET, &close_unmerged_bytes)),
        &close_unmerged_bytes,
    )
    .await
    .unwrap();

    let mut restarted_gauges = features::metrics::DomainGauges::new();
    features::metrics::sample_domain_gauges(&pool, &mut restarted_gauges).await.unwrap();
    let after_restart = pr_gauge_map(&latest_resource_metrics(&meters, &exporter));
    assert_eq!(after_restart.get(&key("example-bot[bot]", "open")), Some(&53));
    assert_eq!(after_restart.get(&key("example-bot[bot]", "merged")), Some(&21));
    assert_eq!(after_restart.get(&key("example-bot[bot]", "closed")), Some(&1));
    assert_eq!(after_restart.get(&key("lorenzolfm", "merged")), Some(&11));

    let skipped =
        features::pull_request_sync::sync_due_projects(&pool, &backfill_github).await.unwrap();
    assert_eq!(skipped.projects_skipped, 1);
    assert_eq!(skipped.pages_fetched, 0);

    let reconcile_github = MockPullRequestPages::from_pages([
        (
            1,
            Ok(features::pull_request_sync::PullRequestPage {
                pull_requests: vec![
                    pr_record(
                        202,
                        "example-bot[bot]",
                        database::types::PullRequestState::Merged,
                        t_merge + time::Duration::minutes(5),
                    ),
                    pr_record(
                        1,
                        "example-bot[bot]",
                        database::types::PullRequestState::Open,
                        base_time - time::Duration::minutes(30),
                    ),
                ],
                has_next: true,
                refreshed_installation_id: None,
            }),
        ),
        (
            2,
            Err(features::pull_request_sync::PullRequestListError::Unavailable(
                "page 2 should never be fetched when page 1 crosses cutoff".to_owned(),
            )),
        ),
    ]);
    let reconciled =
        features::pull_request_sync::sync_all_projects(&pool, &reconcile_github).await.unwrap();
    assert_eq!(reconciled.projects_synced, 1);
    assert_eq!(reconciled.pages_fetched, 1);
    assert_eq!(reconcile_github.requested(), vec![1]);

    features::metrics::sample_domain_gauges(&pool, &mut restarted_gauges).await.unwrap();
    let after_reconcile = pr_gauge_map(&latest_resource_metrics(&meters, &exporter));
    assert_eq!(after_reconcile.get(&key("example-bot[bot]", "merged")), Some(&22));

    let (warns, _warn_guard) = WarnCapture::install();
    let failing_github = MockPullRequestPages::from_pages([(
        1,
        Err(features::pull_request_sync::PullRequestListError::Unavailable(
            "GitHub API returned HTTP 503".to_owned(),
        )),
    )]);
    let failed =
        features::pull_request_sync::sync_all_projects(&pool, &failing_github).await.unwrap();
    assert_eq!(failed.projects_failed, 1);
    assert_eq!(failed.projects_synced, 0);
    let recorded_warns = warns.take();
    assert_eq!(recorded_warns.len(), 1, "{recorded_warns:?}");
    assert_eq!(recorded_warns[0].0, "failed to sync GitHub pull requests; keeping last counts");
    assert_eq!(recorded_warns[0].1.get("project").map(String::as_str), Some("palheiro"));

    features::metrics::sample_domain_gauges(&pool, &mut restarted_gauges).await.unwrap();
    let after_failure = pr_gauge_map(&latest_resource_metrics(&meters, &exporter));
    assert_eq!(after_failure, after_reconcile);
}

#[tokio::test]
async fn pull_request_gauge_bounds_authors_to_top_eight_plus_other() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();

    let repo_id = 909_519;
    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(_) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from("lune").unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from("lune").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                    .unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors: database::types::ci::TrustedAuthors::parse(vec![
                        "lorenzolfm".to_owned(),
                    ])
                    .unwrap(),
                    allow_forks: false,
                },
                default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let now = pool.now().get();
    let author_specs: &[(&str, usize, usize, usize)] = &[
        ("author-01", 5, 5, 0),
        ("author-02", 4, 4, 1),
        ("author-03", 3, 4, 1),
        ("author-04", 2, 4, 1),
        ("author-05", 1, 4, 1),
        ("author-06", 0, 4, 1),
        ("author-07", 2, 2, 0),
        ("author-08a", 1, 1, 1),
        ("author-08b", 1, 1, 1),
        ("author-10", 0, 1, 1),
    ];
    let mut records = Vec::new();
    let mut next_number: i64 = 1;
    for &(author, open_count, merged_count, closed_count) in author_specs {
        for _ in 0..open_count {
            records.push(pr_record(
                next_number,
                author,
                database::types::PullRequestState::Open,
                now - time::Duration::seconds(next_number),
            ));
            next_number += 1;
        }
        for _ in 0..merged_count {
            records.push(pr_record(
                next_number,
                author,
                database::types::PullRequestState::Merged,
                now - time::Duration::seconds(next_number),
            ));
            next_number += 1;
        }
        for _ in 0..closed_count {
            records.push(pr_record(
                next_number,
                author,
                database::types::PullRequestState::Closed,
                now - time::Duration::seconds(next_number),
            ));
            next_number += 1;
        }
    }

    let github = MockPullRequestPages::from_pages([(
        1,
        Ok(features::pull_request_sync::PullRequestPage {
            pull_requests: records,
            has_next: false,
            refreshed_installation_id: None,
        }),
    )]);
    let summary = features::pull_request_sync::sync_due_projects(&pool, &github).await.unwrap();
    assert_eq!(summary.projects_synced, 1);

    let mut gauges = features::metrics::DomainGauges::new();
    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let initial_points = pr_gauge_map(&latest_resource_metrics(&meters, &exporter));
    assert_eq!(initial_points.len(), 9 * 3);
    let key = |author: &str, state: &str| ("lune".to_owned(), author.to_owned(), state.to_owned());
    assert_eq!(initial_points.get(&key("author-01", "open")), Some(&5));
    assert_eq!(initial_points.get(&key("author-08a", "open")), Some(&1));
    assert_eq!(initial_points.get(&key("author-08a", "merged")), Some(&1));
    assert_eq!(initial_points.get(&key("author-08a", "closed")), Some(&1));
    assert!(!initial_points.contains_key(&key("author-08b", "open")));
    assert!(!initial_points.contains_key(&key("author-10", "merged")));
    assert_eq!(initial_points.get(&key("other", "open")), Some(&1));
    assert_eq!(initial_points.get(&key("other", "merged")), Some(&2));
    assert_eq!(initial_points.get(&key("other", "closed")), Some(&2));

    let secret: features::github::WebhookSecret = WEBHOOK_SECRET.parse().unwrap();
    let trusted = features::github::TrustedSenders::default_owner();
    for extra in 0..2 {
        let bytes = pr_webhook_bytes(
            repo_id,
            "lune",
            "opened",
            next_number + extra,
            "author-08b",
            "open",
            false,
            false,
            now + time::Duration::seconds(10 + extra),
        );
        let _ = features::github::ingest_github_webhook(
            &pool,
            &secret,
            &trusted,
            Some(&format!("pr-promote-{extra}")),
            Some("pull_request"),
            Some(&sign_webhook(WEBHOOK_SECRET, &bytes)),
            &bytes,
        )
        .await
        .unwrap();
    }

    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let after_promotion = pr_gauge_map(&latest_resource_metrics(&meters, &exporter));
    assert_eq!(after_promotion.get(&key("author-08b", "open")), Some(&3));
    assert_eq!(after_promotion.get(&key("author-08b", "merged")), Some(&1));
    assert_eq!(after_promotion.get(&key("author-08b", "closed")), Some(&1));
    assert_eq!(after_promotion.get(&key("author-08a", "open")), Some(&0));
    assert_eq!(after_promotion.get(&key("author-08a", "merged")), Some(&0));
    assert_eq!(after_promotion.get(&key("author-08a", "closed")), Some(&0));
    assert_eq!(after_promotion.get(&key("other", "open")), Some(&1));
    assert_eq!(after_promotion.get(&key("other", "merged")), Some(&2));
    assert_eq!(after_promotion.get(&key("other", "closed")), Some(&2));
}

#[tokio::test]
async fn pull_request_merged_state_is_terminal_and_reconcile_page_cap_advances_watermark() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();

    let repo_id = 909_520;
    let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
        features::ci_projects::upsert_project(
            &pool,
            &database::queries::ci_projects::UpsertProjectInput {
                slug: database::types::ProjectSlug::try_from("garimpo").unwrap(),
                github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                github_repo: database::types::GithubRepoName::try_from("garimpo").unwrap(),
                github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                    .unwrap(),
                create_only: false,
                default_branch: None,
                visibility: database::types::ProjectVisibility::Public,
                mode: None,
                trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                    authors: database::types::ci::TrustedAuthors::parse(vec![
                        "lorenzolfm".to_owned(),
                    ])
                    .unwrap(),
                    allow_forks: false,
                },
                default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()]).unwrap(),
                config_override_toml: None,
                cache_name: None,
                enabled: true,
            },
        )
        .await
        .unwrap()
    else {
        panic!("project upsert must succeed");
    };

    let base_time = pool.now().get() - time::Duration::hours(2);
    let initial_github = MockPullRequestPages::from_pages([(
        1,
        Ok(features::pull_request_sync::PullRequestPage {
            pull_requests: vec![pr_record(
                1,
                "lorenzolfm",
                database::types::PullRequestState::Merged,
                base_time,
            )],
            has_next: false,
            refreshed_installation_id: None,
        }),
    )]);
    let summary =
        features::pull_request_sync::sync_due_projects(&pool, &initial_github).await.unwrap();
    assert_eq!(summary.projects_synced, 1);

    let secret: features::github::WebhookSecret = WEBHOOK_SECRET.parse().unwrap();
    let trusted = features::github::TrustedSenders::default_owner();
    let same_second_open = pr_webhook_bytes(
        repo_id,
        "garimpo",
        "opened",
        1,
        "lorenzolfm",
        "open",
        false,
        true,
        base_time,
    );
    let _ = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("pr-same-second-open"),
        Some("pull_request"),
        Some(&sign_webhook(WEBHOOK_SECRET, &same_second_open)),
        &same_second_open,
    )
    .await
    .unwrap();

    let (warns, _warn_guard) = WarnCapture::install();
    let missing_updated_at = serde_json::to_vec(&serde_json::json!({
        "action": "closed",
        "number": 2,
        "sender": { "login": "lorenzolfm" },
        "repository": {
            "id": repo_id,
            "html_url": "https://github.com/lorenzolfm/garimpo",
            "clone_url": "https://github.com/lorenzolfm/garimpo.git"
        },
        "pull_request": {
            "number": 2,
            "state": "closed",
            "merged": false,
            "merged_at": null,
            "draft": false,
            "user": { "login": "lorenzolfm" }
        }
    }))
    .unwrap();
    let _ = features::github::ingest_github_webhook(
        &pool,
        &secret,
        &trusted,
        Some("pr-missing-updated-at"),
        Some("pull_request"),
        Some(&sign_webhook(WEBHOOK_SECRET, &missing_updated_at)),
        &missing_updated_at,
    )
    .await
    .unwrap();
    assert!(
        warns
            .take()
            .iter()
            .any(|(message, _)| message == "skipped pull request gauge update for webhook payload")
    );

    let mut gauges = features::metrics::DomainGauges::new();
    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();
    let key =
        |author: &str, state: &str| ("garimpo".to_owned(), author.to_owned(), state.to_owned());
    let after_webhooks = pr_gauge_map(&latest_resource_metrics(&meters, &exporter));
    assert_eq!(after_webhooks.get(&key("lorenzolfm", "merged")), Some(&1));
    assert_eq!(after_webhooks.get(&key("lorenzolfm", "open")), Some(&0));
    assert_eq!(after_webhooks.get(&key("lorenzolfm", "closed")), Some(&0));

    let raw_client = {
        let (client, connection) =
            tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
        tokio::spawn(async move {
            drop(connection.await);
        });
        client
    };
    let revert_err = raw_client
        .execute(
            "UPDATE project_pull_requests SET state = 'open' WHERE project_id = $1 AND number = 1",
            &[&*project.id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        revert_err.as_db_error().and_then(|db| db.constraint()),
        Some("project_pull_requests_transitions")
    );
    let backwards_watermark = raw_client
        .execute(
            "UPDATE project_pull_request_syncs SET watermark_at = watermark_at - INTERVAL '1 hour' \
             WHERE project_id = $1",
            &[&*project.id],
        )
        .await
        .unwrap_err();
    assert_eq!(
        backwards_watermark.as_db_error().and_then(|db| db.constraint()),
        Some("project_pull_request_syncs_transitions")
    );

    let burst_time = base_time + time::Duration::hours(1);
    let burst_pages = (1..=features::pull_request_sync::RECONCILE_PAGES_MAX).map(|page| {
        (
            page,
            Ok(features::pull_request_sync::PullRequestPage {
                pull_requests: vec![pr_record(
                    100 + i64::from(page),
                    "lorenzolfm",
                    database::types::PullRequestState::Merged,
                    burst_time - time::Duration::seconds(i64::from(page)),
                )],
                has_next: true,
                refreshed_installation_id: None,
            }),
        )
    });
    let burst_github = MockPullRequestPages::from_pages(burst_pages);
    let burst_summary =
        features::pull_request_sync::sync_all_projects(&pool, &burst_github).await.unwrap();
    assert_eq!(burst_summary.projects_synced, 1);
    assert_eq!(
        burst_summary.pages_fetched,
        u32::from(features::pull_request_sync::RECONCILE_PAGES_MAX)
    );

    let steady_github = MockPullRequestPages::from_pages([
        (
            1,
            Ok(features::pull_request_sync::PullRequestPage {
                pull_requests: vec![pr_record(
                    101,
                    "lorenzolfm",
                    database::types::PullRequestState::Merged,
                    burst_time - time::Duration::minutes(10),
                )],
                has_next: true,
                refreshed_installation_id: None,
            }),
        ),
        (
            2,
            Err(features::pull_request_sync::PullRequestListError::Unavailable(
                "page 2 should not be fetched once watermark advanced past burst".to_owned(),
            )),
        ),
    ]);
    let steady_summary =
        features::pull_request_sync::sync_all_projects(&pool, &steady_github).await.unwrap();
    assert_eq!(steady_summary.projects_synced, 1);
    assert_eq!(steady_summary.pages_fetched, 1);
    assert_eq!(steady_github.requested(), vec![1]);
}

fn f64_gauge_points(
    exported: &opentelemetry_sdk::metrics::data::ResourceMetrics,
    name: &str,
) -> Vec<(std::collections::BTreeMap<String, String>, f64)> {
    exported
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| metric.name() == name)
        .flat_map(|metric| {
            let opentelemetry_sdk::metrics::data::AggregatedMetrics::F64(
                opentelemetry_sdk::metrics::data::MetricData::Gauge(gauge),
            ) = metric.data()
            else {
                panic!("{name} must be an f64 gauge");
            };
            gauge
                .data_points()
                .map(|point| (attrs_map(point.attributes()), point.value()))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn delivery_gauges_export_the_last_readings_and_nothing_once_the_leader_is_gone() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let queued = |slug: &str, lane: &str, value: f64| features::delivery::Reading {
        metric: features::delivery::JOB_QUEUED_OLDEST,
        labels: vec![
            (features::metrics::ATTR_PROJECT_SLUG, slug.to_owned()),
            (features::delivery::ATTR_JOB_LANE, lane.to_owned()),
        ],
        value,
    };
    let failures = features::delivery::Reading {
        metric: features::delivery::JOB_NETWORK_FAILURES,
        labels: vec![(features::metrics::ATTR_PROJECT_SLUG, "despesas".to_owned())],
        value: 2.0,
    };
    let point = |slug: &str, lane: &str, value: f64| {
        let labels = [
            (features::metrics::ATTR_PROJECT_SLUG, slug),
            (features::delivery::ATTR_JOB_LANE, lane),
        ];
        (bt(&labels), value)
    };

    let gauges = features::delivery::Gauges::new();
    gauges.record(vec![queued("lune", "build", 8_700.0), queued("elo", "deploy", 780.0), failures]);
    let snapshot = latest_resource_metrics(&meters, &exporter);
    let mut waits = f64_gauge_points(&snapshot, features::delivery::JOB_QUEUED_OLDEST);
    waits.sort_by(|left, right| left.1.total_cmp(&right.1));
    assert_eq!(waits, [point("elo", "deploy", 780.0), point("lune", "build", 8_700.0)]);
    assert_eq!(
        f64_gauge_points(&snapshot, features::delivery::JOB_NETWORK_FAILURES),
        [(bt(&[(features::metrics::ATTR_PROJECT_SLUG, "despesas")]), 2.0)]
    );

    gauges.record(vec![queued("lune", "build", 60.0)]);
    let snapshot = latest_resource_metrics(&meters, &exporter);
    assert_eq!(
        f64_gauge_points(&snapshot, features::delivery::JOB_QUEUED_OLDEST),
        [point("lune", "build", 60.0)]
    );

    drop(gauges);
    exporter.reset();
    meters.force_flush().unwrap();
    for exported in exporter.get_finished_metrics().unwrap() {
        assert_eq!(f64_gauge_points(&exported, features::delivery::JOB_QUEUED_OLDEST), []);
    }
}

#[tokio::test]
async fn worker_headroom_and_job_size_metrics_use_bounded_labels_and_omit_stale() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool =
        database::testing::pool(test_database.url(), std::num::NonZeroU16::new(4).unwrap(), wait)
            .unwrap();

    let pair_and_hb = |name: &'static str, cores_free: u32, mem_avail: u32| {
        let pool = pool.clone();
        async move {
            let token = features::ci_workers::create_pairing_token(
                &pool,
                &database::types::ci::Labels::empty(),
                &database::types::ci::CodeRule::AnyRun,
                Some(name.parse().unwrap()),
                database::queries::ci_workers::PairingTokenTtl::try_new(
                    std::time::Duration::from_mins(5),
                )
                .unwrap(),
            )
            .await
            .unwrap();
            let features::ci_workers::PairOutcome::Paired { worker, .. } =
                features::ci_workers::pair_worker(
                    &pool,
                    token.token.as_str(),
                    name.parse().unwrap(),
                    database::types::ci::WorkerTarget::X86_64Linux,
                    database::queries::ci_workers::WorkerHardware {
                        cpu_cores: database::types::PositiveInteger::try_from(16).unwrap(),
                        memory_mib: database::types::PositiveInteger::try_from(32_768).unwrap(),
                        disk_free_mib: database::types::NonNegativeBigint::try_from(100_000)
                            .unwrap(),
                    },
                    database::types::ci::WorkerCapabilities::new(
                        database::types::ci::NixCapability::Available { eval_jobs: true },
                        false,
                        false,
                    ),
                    database::types::ci::Labels::empty(),
                    database::types::ci::MaxConcurrency::try_new(2).unwrap(),
                    true,
                )
                .await
                .unwrap()
            else {
                panic!("expected paired worker");
            };
            let headroom = database::queries::ci_workers::WorkerHeadroom::try_from_raw(
                Some(cores_free),
                Some(mem_avail),
                Some(120_000),
                Some(90_000),
                Some(false),
            )
            .unwrap();
            let (hb, _) = features::ci_workers::heartbeat(
                &pool,
                worker.id,
                database::queries::ci_workers::WorkerHardware {
                    cpu_cores: database::types::PositiveInteger::try_from(16).unwrap(),
                    memory_mib: database::types::PositiveInteger::try_from(32_768).unwrap(),
                    disk_free_mib: database::types::NonNegativeBigint::try_from(100_000).unwrap(),
                },
                database::types::ci::WorkerCapabilities::new(
                    database::types::ci::NixCapability::Available { eval_jobs: true },
                    false,
                    false,
                ),
                true,
                None,
                Vec::new(),
                None,
                headroom,
            )
            .await
            .unwrap();
            assert!(matches!(hb, database::queries::ci_workers::HeartbeatOutcome::Recorded(_)));
            worker.id
        }
    };

    let fresh_id = pair_and_hb("fresh-box", 6_000, 16_384).await;
    let stale_id = pair_and_hb("stale-box", 8_000, 24_576).await;
    assert_ne!(fresh_id, stale_id);

    let (pg, pg_conn) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    let pg_task = tokio::spawn(async move {
        drop(pg_conn.await);
    });
    pg.execute("ALTER TABLE workers DISABLE TRIGGER workers_revoked_is_terminal", &[])
        .await
        .unwrap();
    pg.execute(
        "UPDATE workers \
         SET created_at = created_at - INTERVAL '2 minutes', \
             headroom_reported_at = headroom_reported_at - INTERVAL '45 seconds' \
         WHERE id = $1",
        &[&*stale_id],
    )
    .await
    .unwrap();
    pg.execute("ALTER TABLE workers ENABLE TRIGGER workers_revoked_is_terminal", &[])
        .await
        .unwrap();

    let mut gauges = features::metrics::DomainGauges::new();
    features::metrics::sample_domain_gauges(&pool, &mut gauges).await.unwrap();

    let project_slug: database::types::ProjectSlug = "garimpo".parse().unwrap();
    let worker_name: database::types::WorkerName = "fresh-box".parse().unwrap();
    let usage = database::queries::job_resources::JobResourceUsage::try_from_raw(
        Some(2_048),
        Some(10_000),
        Some(2_500),
        Some(4_000),
    )
    .unwrap();
    features::metrics::record_job_resource_usage(
        features::metrics::JobResourceMetricTarget {
            project_slug: &project_slug,
            job_kind: database::types::JobKind::NixBuild,
            required_arch: database::types::WorkerArch::X86_64,
            worker_name: &worker_name,
        },
        &usage,
    );

    let snapshot = latest_resource_metrics(&meters, &exporter);

    let cores_pts = f64_gauge_points(&snapshot, features::metrics::WORKER_HEADROOM_CORES_FREE);
    assert_eq!(cores_pts.len(), 1, "stale worker must not emit free cores");
    assert_eq!(cores_pts[0].0, bt(&[(features::metrics::ATTR_WORKER_NAME, "fresh-box")]));
    assert!((cores_pts[0].1 - 6.0).abs() < 1e-6);

    let mem_pts = u64_gauge_points(&snapshot, features::metrics::WORKER_HEADROOM_MEMORY_AVAILABLE);
    assert_eq!(mem_pts, vec![(bt(&[(features::metrics::ATTR_WORKER_NAME, "fresh-box")]), 16_384)]);

    let age_pts = u64_gauge_points(&snapshot, features::metrics::WORKER_HEADROOM_AGE);
    assert_eq!(age_pts.len(), 2, "both fresh and stale workers emit headroom age");

    let peak_pts = f64_histogram_points(&snapshot, features::metrics::JOB_PEAK_MEMORY);
    assert_eq!(peak_pts.len(), 1);
    assert_eq!(
        peak_pts[0].attrs,
        bt(&[
            (features::metrics::ATTR_PROJECT_SLUG, "garimpo"),
            (features::metrics::ATTR_JOB_KIND, "nix_build"),
            (features::metrics::ATTR_WORKER_ARCH, "x86_64"),
            (features::metrics::ATTR_WORKER_NAME, "fresh-box"),
        ])
    );
    assert!(
        !peak_pts[0].attrs.contains_key(features::metrics::ATTR_CHECK_NAME),
        "job size metrics must never attach PR-controlled check.name label"
    );
    assert!((peak_pts[0].sum - 2_048.0).abs() < 1e-6);

    pg_task.abort();
}

#[tokio::test]
async fn pull_request_author_counts_batch_parity_and_single_select_query() {
    let exporter = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(exporter.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let connections = std::num::NonZeroU16::new(4).unwrap();
    let setup_pool = database::testing::pool(test_database.url(), connections, wait).unwrap();

    let upsert = async |slug: &str, repo_id: i64, enabled: bool| -> database::types::ProjectId {
        let database::queries::ci_projects::UpsertProjectOutcome::Upserted(project) =
            features::ci_projects::upsert_project(
                &setup_pool,
                &database::queries::ci_projects::UpsertProjectInput {
                    slug: database::types::ProjectSlug::try_from(slug).unwrap(),
                    github_owner: database::types::GithubLogin::try_from("lorenzolfm").unwrap(),
                    github_repo: database::types::GithubRepoName::try_from(slug).unwrap(),
                    github_repo_id: database::types::PositiveBigint::try_from(repo_id).unwrap(),
                    installation_id: database::types::PositiveBigint::try_from(INSTALLATION_ID)
                        .unwrap(),
                    create_only: false,
                    default_branch: None,
                    visibility: database::types::ProjectVisibility::Public,
                    mode: None,
                    trust_policy: database::types::ci::TrustPolicy::TrustedAuthorsOnly {
                        authors: database::types::ci::TrustedAuthors::parse(vec![
                            "lorenzolfm".to_owned(),
                        ])
                        .unwrap(),
                        allow_forks: false,
                    },
                    default_labels: database::types::ci::Labels::parse(vec!["nix".to_owned()])
                        .unwrap(),
                    config_override_toml: None,
                    cache_name: None,
                    enabled,
                },
            )
            .await
            .unwrap()
        else {
            panic!("project upsert for {slug} must succeed");
        };
        project.id
    };

    let alpha_id = upsert("alpha", 909_601, true).await;
    let gamma_id = upsert("gamma", 909_602, true).await;
    let beta_id = upsert("beta", 909_603, true).await;
    let delta_id = upsert("delta", 909_604, true).await;
    let exact_eight_id = upsert("exact-eight", 909_607, true).await;
    let disabled_id = upsert("disabled-proj", 909_605, false).await;
    let unsynced_id = upsert("unsynced-proj", 909_606, true).await;

    let empty_counts = setup_pool
        .read(async move |connection| {
            database::queries::pull_requests::count_pull_requests_by_author(connection).await
        })
        .await
        .unwrap();
    assert_eq!(empty_counts, Vec::new());

    let now = setup_pool.now().get();
    let make_records = |specs: &[(&str, usize, usize, usize)]| {
        let mut records = Vec::new();
        let mut next_number: i64 = 1;
        for &(author, open_count, merged_count, closed_count) in specs {
            for (count, state) in [
                (open_count, database::types::PullRequestState::Open),
                (merged_count, database::types::PullRequestState::Merged),
                (closed_count, database::types::PullRequestState::Closed),
            ] {
                for _ in 0..count {
                    records.push(database::queries::pull_requests::PullRequestRecord {
                        number: database::types::PositiveBigint::try_from(next_number).unwrap(),
                        author: database::types::PullRequestAuthor::try_from(author).unwrap(),
                        state,
                        github_updated_at: now - time::Duration::seconds(next_number),
                    });
                    next_number += 1;
                }
            }
        }
        records
    };

    let beta_records = make_records(&[("alice", 2, 0, 1), ("other", 0, 1, 0)]);
    let delta_records = make_records(&[("bob", 1, 0, 0), ("carol", 0, 1, 0)]);
    let exact_eight_records = make_records(&[
        ("dev-1", 1, 0, 0),
        ("dev-2", 0, 1, 0),
        ("dev-3", 0, 0, 1),
        ("dev-4", 1, 0, 0),
        ("dev-5", 0, 1, 0),
        ("dev-6", 0, 0, 1),
        ("dev-7", 1, 0, 0),
        ("dev-8", 0, 1, 0),
    ]);
    let gamma_records = make_records(&[
        ("author-01", 5, 5, 0),
        ("author-02", 4, 4, 1),
        ("author-03", 3, 4, 1),
        ("author-04", 2, 4, 1),
        ("other", 1, 4, 1),
        ("author-06", 0, 4, 1),
        ("author-07", 2, 2, 0),
        ("author-08a", 1, 1, 1),
        ("author-08b", 1, 1, 1),
        ("author-10", 0, 1, 1),
    ]);
    let disabled_records = make_records(&[("ignored", 2, 1, 0)]);
    let unsynced_records = make_records(&[("ignored", 2, 1, 0)]);

    setup_pool
        .write(async move |connection| {
            database::queries::pull_requests::record_project_pull_request_sync(
                connection, alpha_id, now,
            )
            .await?;
            database::queries::pull_requests::upsert_pull_requests(
                connection,
                beta_id,
                &beta_records,
            )
            .await?;
            database::queries::pull_requests::record_project_pull_request_sync(
                connection, beta_id, now,
            )
            .await?;
            database::queries::pull_requests::upsert_pull_requests(
                connection,
                delta_id,
                &delta_records,
            )
            .await?;
            database::queries::pull_requests::record_project_pull_request_sync(
                connection, delta_id, now,
            )
            .await?;
            database::queries::pull_requests::upsert_pull_requests(
                connection,
                exact_eight_id,
                &exact_eight_records,
            )
            .await?;
            database::queries::pull_requests::record_project_pull_request_sync(
                connection,
                exact_eight_id,
                now,
            )
            .await?;
            database::queries::pull_requests::upsert_pull_requests(
                connection,
                gamma_id,
                &gamma_records,
            )
            .await?;
            database::queries::pull_requests::record_project_pull_request_sync(
                connection, gamma_id, now,
            )
            .await?;
            database::queries::pull_requests::upsert_pull_requests(
                connection,
                disabled_id,
                &disabled_records,
            )
            .await?;
            database::queries::pull_requests::record_project_pull_request_sync(
                connection,
                disabled_id,
                now,
            )
            .await?;
            database::queries::pull_requests::upsert_pull_requests(
                connection,
                unsynced_id,
                &unsynced_records,
            )
            .await?;
            Ok(())
        })
        .await
        .unwrap();

    let count_selects = || -> u64 {
        meters.force_flush().unwrap();
        let finished = exporter.get_finished_metrics().unwrap();
        let last = finished.last().unwrap();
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
            .filter(|point| {
                point.attributes().any(|kv| {
                    kv.key.as_str() == "db.operation.name" && kv.value.as_str() == "SELECT"
                })
            })
            .map(|point| point.count())
            .sum()
    };

    let observed_pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
    let _warmup = observed_pool
        .read(async move |connection| {
            database::queries::pull_requests::count_pull_requests_by_author(connection).await
        })
        .await
        .unwrap();

    let before = count_selects();
    let counts = observed_pool
        .read(async move |connection| {
            database::queries::pull_requests::count_pull_requests_by_author(connection).await
        })
        .await
        .unwrap();
    let after = count_selects();

    assert_eq!(after - before, 1, "count_pull_requests_by_author must run in 1 SQL SELECT query");

    let row = |slug: &str, author: &str, open: u64, merged: u64, closed: u64| {
        let project_slug = database::types::ProjectSlug::try_from(slug).unwrap();
        let label = if author == database::queries::pull_requests::PULL_REQUEST_OTHER_AUTHOR {
            database::queries::pull_requests::PullRequestAuthorLabel::other()
        } else {
            database::queries::pull_requests::PullRequestAuthorLabel::from_author(
                database::types::PullRequestAuthor::try_from(author).unwrap(),
            )
        };
        [
            database::queries::pull_requests::PullRequestAuthorCount {
                project_slug: project_slug.clone(),
                author: label.clone(),
                state: database::types::PullRequestState::Open,
                pull_requests: open,
            },
            database::queries::pull_requests::PullRequestAuthorCount {
                project_slug: project_slug.clone(),
                author: label.clone(),
                state: database::types::PullRequestState::Merged,
                pull_requests: merged,
            },
            database::queries::pull_requests::PullRequestAuthorCount {
                project_slug,
                author: label,
                state: database::types::PullRequestState::Closed,
                pull_requests: closed,
            },
        ]
    };

    let expected: Vec<database::queries::pull_requests::PullRequestAuthorCount> = [
        row("beta", "alice", 2, 0, 1),
        row("beta", "other", 0, 1, 0),
        row("delta", "bob", 1, 0, 0),
        row("delta", "carol", 0, 1, 0),
        row("exact-eight", "dev-1", 1, 0, 0),
        row("exact-eight", "dev-2", 0, 1, 0),
        row("exact-eight", "dev-3", 0, 0, 1),
        row("exact-eight", "dev-4", 1, 0, 0),
        row("exact-eight", "dev-5", 0, 1, 0),
        row("exact-eight", "dev-6", 0, 0, 1),
        row("exact-eight", "dev-7", 1, 0, 0),
        row("exact-eight", "dev-8", 0, 1, 0),
        row("gamma", "author-01", 5, 5, 0),
        row("gamma", "author-02", 4, 4, 1),
        row("gamma", "author-03", 3, 4, 1),
        row("gamma", "author-04", 2, 4, 1),
        row("gamma", "author-06", 0, 4, 1),
        row("gamma", "author-07", 2, 2, 0),
        row("gamma", "author-08a", 1, 1, 1),
        row("gamma", "other", 2, 6, 3),
    ]
    .into_iter()
    .flatten()
    .collect();

    assert_eq!(counts, expected);

    let (pg, pg_conn) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    let pg_task = tokio::spawn(async move {
        drop(pg_conn.await);
    });

    let overflow = pg
        .query("SELECT * FROM count_pull_requests_by_author_batch(1, 8, 'other')", &[])
        .await
        .unwrap_err();
    assert_eq!(overflow.code(), Some(&tokio_postgres::error::SqlState::PROGRAM_LIMIT_EXCEEDED));

    for null_sql in [
        "SELECT * FROM count_pull_requests_by_author_batch(NULL, 8, 'other')",
        "SELECT * FROM count_pull_requests_by_author_batch(8, NULL, 'other')",
        "SELECT * FROM count_pull_requests_by_author_batch(8, 8, NULL)",
    ] {
        let err = pg.query(null_sql, &[]).await.unwrap_err();
        assert_eq!(
            err.code(),
            Some(&tokio_postgres::error::SqlState::NULL_VALUE_NOT_ALLOWED),
            "expected null_value_not_allowed for: {null_sql}",
        );
    }

    for invalid_sql in [
        "SELECT * FROM count_pull_requests_by_author_batch(0, 8, 'other')",
        "SELECT * FROM count_pull_requests_by_author_batch(-1, 8, 'other')",
        "SELECT * FROM count_pull_requests_by_author_batch(8, 0, 'other')",
        "SELECT * FROM count_pull_requests_by_author_batch(8, -1, 'other')",
        "SELECT * FROM count_pull_requests_by_author_batch(8, 8, '')",
    ] {
        let err = pg.query(invalid_sql, &[]).await.unwrap_err();
        assert_eq!(
            err.code(),
            Some(&tokio_postgres::error::SqlState::CHECK_VIOLATION),
            "expected check_violation for: {invalid_sql}",
        );
    }

    pg_task.abort();
}
