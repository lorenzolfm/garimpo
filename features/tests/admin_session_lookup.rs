#[tokio::test]
async fn session_lookup_loads_session_and_active_admin_in_one_sql_query() {
    let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let connections = std::num::NonZeroU16::new(2).unwrap();
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let setup_pool = database::testing::pool(test_database.url(), connections, wait).unwrap();

    let cipher = seal::testing::cipher();
    let indexes = blind_index::testing::indexes();
    let hasher = password::Hasher::new(std::num::NonZeroU8::MIN);
    let email =
        features::admins::Email::try_from("lookup-one-query@example.com".to_owned()).unwrap();
    let features::admins::PrepareOutcome::Prepared(prepared) =
        features::admins::prepare(&setup_pool, &hasher, &cipher, &indexes, &email).await.unwrap()
    else {
        panic!("email should be available");
    };
    let password = password::Password::try_from(prepared.password().expose().to_owned()).unwrap();
    let host = database::queries::admin_users::Host::try_from("garimpo-test".to_owned()).unwrap();
    let created = features::admins::create(&setup_pool, prepared, &host).await.unwrap();
    assert!(matches!(created, features::admins::CreateOutcome::Created(_)));

    let client_address = database::queries::admin_user_auth_attempts::ClientAddress::from(
        std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
    );
    let features::admin_sessions::SignInOutcome::SignedIn(signed_in) =
        features::admin_sessions::sign_in(
            &setup_pool,
            &hasher,
            &cipher,
            &indexes,
            &email,
            password,
            features::admin_totp::Offered::Nothing,
            client_address,
        )
        .await
        .unwrap()
    else {
        panic!("fresh admin should sign in");
    };

    let count_selects = || -> u64 {
        meters.force_flush().unwrap();
        let exported = metrics.get_finished_metrics().unwrap();
        let last = exported.last().unwrap();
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
    let digest = signed_in.token.digest();
    let seen = observed_pool
        .write(async move |connection| features::admin_sessions::seen(connection, &digest).await)
        .await
        .unwrap();
    assert!(matches!(seen, features::admin_sessions::Seen::Open(_)));

    let before = count_selects();
    let digest = signed_in.token.digest();
    let seen_again = observed_pool
        .write(async move |connection| features::admin_sessions::seen(connection, &digest).await)
        .await
        .unwrap();
    assert!(matches!(seen_again, features::admin_sessions::Seen::Open(_)));
    let after = count_selects();

    assert_eq!(after - before, 1, "look_up must load session + active admin in 1 SQL query");
}
