#[tokio::test]
async fn unified_transaction_failure_increments_unanswered_metric() {
    let metrics = opentelemetry_sdk::metrics::InMemoryMetricExporter::default();
    let reader = opentelemetry_sdk::metrics::PeriodicReader::builder(metrics.clone()).build();
    let meters =
        opentelemetry_sdk::metrics::SdkMeterProvider::builder().with_reader(reader).build();
    opentelemetry::global::set_meter_provider(meters.clone());

    let test_database = database::testing::test_database().await;
    let connections = std::num::NonZeroU16::new(2).unwrap();
    let wait = database::WaitTimeout::new(std::time::Duration::from_secs(10)).unwrap();
    let pool = database::testing::pool(test_database.url(), connections, wait).unwrap();
    let (client, connection) =
        tokio_postgres::connect(test_database.url(), tokio_postgres::NoTls).await.unwrap();
    tokio::spawn(connection);

    let refuse = "ALTER TABLE admin_logs ADD CONSTRAINT admin_logs_refused CHECK (FALSE) NOT VALID";
    client.batch_execute(refuse).await.unwrap();

    let cipher = seal::testing::cipher();
    let method = database::queries::admin_logs::Method::new(
        database::queries::admin_logs::SERVICE,
        "WhoAmI",
    )
    .unwrap();
    let call_one = features::admin_logs::SealedCall::seal(&cipher, method, b"", None).unwrap();
    let failed_one = features::admin_logs::log_answer(
        &pool,
        call_one,
        None,
        database::queries::admin_logs::Code::Ok,
    )
    .await;
    assert!(failed_one.is_err(), "expected CHECK constraint failure: {failed_one:?}");

    let call_two = features::admin_logs::SealedCall::seal(&cipher, method, b"", None).unwrap();
    let token = features::admin_sessions::Token::from_text(&"A".repeat(43)).unwrap();
    let failed_two = features::admin_logs::run_step_up_pre_hash(&pool, call_two, &token).await;
    assert!(failed_two.is_err(), "expected CHECK constraint failure on pre_hash_tx");

    meters.force_flush().unwrap();
    let exported = metrics.get_finished_metrics().unwrap();
    let last = exported.last().unwrap();
    let unanswered: Vec<u64> = last
        .scope_metrics()
        .flat_map(opentelemetry_sdk::metrics::data::ScopeMetrics::metrics)
        .filter(|metric| metric.name() == "admin.logs.unanswered")
        .flat_map(|metric| {
            let opentelemetry_sdk::metrics::data::AggregatedMetrics::U64(
                opentelemetry_sdk::metrics::data::MetricData::Sum(sum),
            ) = metric.data()
            else {
                panic!("admin.logs.unanswered is a sum of whole numbers");
            };
            sum.data_points()
                .map(opentelemetry_sdk::metrics::data::SumDataPoint::value)
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(unanswered, [2]);
}
