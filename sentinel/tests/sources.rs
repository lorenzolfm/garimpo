#[test]
fn a_prometheus_vector_parses_into_labelled_samples() {
    let body = br#"{"status":"success","data":{"resultType":"vector","result":[
        {"metric":{"namespace":"default","pod":"grafana-6487488b99-rprjl"},
         "value":[1797122241.936,"4"]},
        {"metric":{"namespace":"default","pod":"x"},"value":[1797122241.936,"NaN"]},
        {"metric":{},"value":[1797122241.936,"+Inf"]}
    ]}}"#;
    let samples = sentinel::sources::parse_vector(body).unwrap();
    assert_eq!(samples.len(), 3);
    assert_eq!(samples[0].label("pod"), Some("grafana-6487488b99-rprjl"));
    assert!((samples[0].value() - 4.0).abs() < f64::EPSILON);
    assert!(samples[1].value().is_nan());
    assert!(samples[2].value().is_infinite());
}

#[test]
fn a_scalar_result_is_one_unlabelled_sample() {
    let body = br#"{"status":"success","data":{"resultType":"scalar","result":[1.0,"7"]}}"#;
    let samples = sentinel::sources::parse_vector(body).unwrap();
    assert_eq!(samples.len(), 1);
    assert!(samples[0].labels().is_empty());
}

#[test]
fn a_failed_query_reports_the_servers_reason() {
    let body = br#"{"status":"error","errorType":"bad_data","error":"parse error at char 3"}"#;
    assert_eq!(
        sentinel::sources::parse_vector(body).unwrap_err(),
        sentinel::sources::SourceError::Failed {
            error_type: "bad_data".to_owned(),
            error: "parse error at char 3".to_owned(),
        }
    );
}

#[test]
fn a_matrix_is_not_mistaken_for_a_vector() {
    let body = br#"{"status":"success","data":{"resultType":"matrix","result":[]}}"#;
    assert!(matches!(
        sentinel::sources::parse_vector(body),
        Err(sentinel::sources::SourceError::UnexpectedResult { .. })
    ));
}

#[test]
fn bad_sample_values_are_refused() {
    let body = br#"{"status":"success","data":{"resultType":"vector","result":[
        {"metric":{},"value":[1,"four"]}]}}"#;
    assert!(matches!(
        sentinel::sources::parse_vector(body),
        Err(sentinel::sources::SourceError::InvalidValue { .. })
    ));
}

#[test]
fn loki_streams_flatten_newest_first() {
    let body = br#"{"status":"success","data":{"resultType":"streams","result":[
        {"stream":{"service_name":"atlas"},"values":[["1797107116489612176","older"]]},
        {"stream":{"service_name":"atlas"},"values":[["1797107202889437978","newest"],
                                                     ["1797107119058902966","middle"]]}
    ]}}"#;
    let lines = sentinel::sources::parse_streams(body).unwrap();
    let texts: Vec<&str> = lines.iter().map(sentinel::sources::LogLine::line).collect();
    assert_eq!(texts, ["newest", "middle", "older"]);
}

#[test]
fn grafana_alerts_parse_with_state_and_start() {
    let body = br#"[
      {"labels":{"alertname":"Raspberry Pi is under-voltage","severity":"warning",
                  "instance":"homelab-0"},
       "annotations":{"summary":"A Pi has been under-voltage for 30 minutes.",
                      "runbook":"vcgencmd get_throttled"},
       "startsAt":"2026-12-12T20:00:00.000Z","endsAt":"2026-12-13T01:00:00Z",
       "generatorURL":"https://grafana.lorenzo.sh/alerting/grafana/node-undervoltage/view",
       "fingerprint":"abc","status":{"state":"active","silencedBy":[],"inhibitedBy":[]}},
      {"labels":{"alertname":"silenced"},"annotations":{},"startsAt":"2026-12-12T20:00:00Z",
       "generatorURL":"javascript:alert(1)","status":{"state":"suppressed"}}
    ]"#;
    let alerts = sentinel::sources::parse_alerts(body).unwrap();
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0].state(), sentinel::sources::AlertState::Active);
    assert_eq!(alerts[0].starts_at().hour(), 20);
    assert_eq!(alerts[0].labels()["instance"], "homelab-0");
    assert_eq!(alerts[1].state(), sentinel::sources::AlertState::Suppressed);
    assert_eq!(alerts[1].generator_url(), None);
}

#[test]
fn an_alert_with_a_bad_start_time_is_refused() {
    let body = br#"[{"labels":{},"annotations":{},"startsAt":"yesterday"}]"#;
    assert!(matches!(
        sentinel::sources::parse_alerts(body),
        Err(sentinel::sources::SourceError::InvalidTime { .. })
    ));
}

#[test]
fn oversized_bodies_are_refused_before_parsing() {
    let body = vec![b' '; sentinel::sources::BODY_BYTES_MAX + 1];
    assert!(matches!(
        sentinel::sources::parse_vector(&body),
        Err(sentinel::sources::SourceError::TooLarge { .. })
    ));
    assert!(matches!(
        sentinel::sources::parse_alerts(&body),
        Err(sentinel::sources::SourceError::TooLarge { .. })
    ));
}

const SIXTEEN_MIB: usize = 16 * 1024 * 1024;
const SIXTY_FOUR_KIB: usize = 64 * 1024;

fn padded(json: &str, len: usize) -> Vec<u8> {
    let mut body = json.as_bytes().to_vec();
    body.resize(len, b' ');
    body
}

fn vector_body(series: &[serde_json::Value]) -> Vec<u8> {
    serde_json::json!({"status": "success", "data": {"resultType": "vector", "result": series}})
        .to_string()
        .into_bytes()
}

fn series(labels: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({"metric": labels, "value": [1, "1"]})
}

fn streams_body(values: &[(String, String)]) -> Vec<u8> {
    serde_json::json!({"status": "success", "data": {"resultType": "streams",
        "result": [{"stream": {}, "values": values}]}})
    .to_string()
    .into_bytes()
}

fn alert(state: &str, generator_url: &str) -> serde_json::Value {
    serde_json::json!({"labels": {"alertname": "a"}, "annotations": {},
        "startsAt": "2026-12-12T20:00:00Z", "generatorURL": generator_url,
        "status": {"state": state}})
}

fn too_many(what: &'static str, count: usize, max: usize) -> sentinel::sources::SourceError {
    sentinel::sources::SourceError::TooMany { what, count, max }
}

#[test]
fn a_body_of_exactly_sixteen_mebibytes_is_parsed() {
    let vector =
        padded(r#"{"status":"success","data":{"resultType":"vector","result":[]}}"#, SIXTEEN_MIB);
    assert_eq!(sentinel::sources::parse_vector(&vector).unwrap(), []);
    let alerts = padded("[]", SIXTEEN_MIB);
    assert_eq!(sentinel::sources::parse_alerts(&alerts).unwrap(), []);
    let over = padded("[]", SIXTEEN_MIB + 1);
    assert_eq!(
        sentinel::sources::parse_alerts(&over).unwrap_err(),
        sentinel::sources::SourceError::TooLarge { bytes: SIXTEEN_MIB + 1, max: SIXTEEN_MIB }
    );
}

#[test]
fn prometheus_special_values_parse_as_floats() {
    assert!(sentinel::sources::parse_value("NaN").unwrap().is_nan());
    assert_eq!(sentinel::sources::parse_value("+Inf").unwrap(), f64::INFINITY);
    assert_eq!(sentinel::sources::parse_value("Inf").unwrap(), f64::INFINITY);
    assert_eq!(sentinel::sources::parse_value("-Inf").unwrap(), f64::NEG_INFINITY);
    assert_eq!(sentinel::sources::parse_value("-2.5e3").unwrap(), -2500.0);
    assert_eq!(
        sentinel::sources::parse_value("").unwrap_err(),
        sentinel::sources::SourceError::InvalidValue { value: String::new() }
    );
}

#[test]
fn a_scalar_result_keeps_its_value() {
    let body = br#"{"status":"success","data":{"resultType":"scalar","result":[1.0,"-Inf"]}}"#;
    let samples = sentinel::sources::parse_vector(body).unwrap();
    assert_eq!(
        samples,
        [sentinel::sources::Sample::new(std::collections::BTreeMap::new(), f64::NEG_INFINITY)]
    );
}

#[test]
fn a_failed_query_without_an_error_type_reports_its_status() {
    let body = br#"{"status":"error"}"#;
    assert_eq!(
        sentinel::sources::parse_vector(body).unwrap_err(),
        sentinel::sources::SourceError::Failed {
            error_type: "error".to_owned(),
            error: String::new()
        }
    );
}

#[test]
fn a_successful_response_without_data_is_refused() {
    let body = br#"{"status":"success"}"#;
    assert!(matches!(
        sentinel::sources::parse_streams(body),
        Err(sentinel::sources::SourceError::Json { .. })
    ));
}

#[test]
fn a_vector_holds_at_most_ten_thousand_series() {
    let max = sentinel::sources::SERIES_MAX;
    let one = series(&serde_json::json!({}));
    let full = vector_body(&vec![one.clone(); max]);
    assert_eq!(sentinel::sources::parse_vector(&full).unwrap().len(), max);
    let over = vector_body(&vec![one; max + 1]);
    assert_eq!(
        sentinel::sources::parse_vector(&over).unwrap_err(),
        too_many("series", max + 1, max)
    );
}

#[test]
fn a_series_holds_a_bounded_number_of_labels() {
    let max = sentinel::sources::LABELS_PER_SERIES_MAX;
    let labels = |count: usize| -> serde_json::Value {
        (0..count).map(|index| (format!("l{index}"), serde_json::json!("v"))).collect()
    };
    let full = vector_body(&[series(&labels(max))]);
    assert_eq!(sentinel::sources::parse_vector(&full).unwrap()[0].labels().len(), max);
    let over = vector_body(&[series(&labels(max + 1))]);
    assert_eq!(
        sentinel::sources::parse_vector(&over).unwrap_err(),
        too_many("labels on one series", max + 1, max)
    );
}

#[test]
fn a_label_value_holds_a_bounded_number_of_bytes() {
    let max = sentinel::sources::LABEL_VALUE_MAX_BYTES;
    let full = vector_body(&[series(&serde_json::json!({"pod": "p".repeat(max)}))]);
    assert_eq!(
        sentinel::sources::parse_vector(&full).unwrap()[0].label("pod").map(str::len),
        Some(max)
    );
    let over = vector_body(&[series(&serde_json::json!({"pod": "p".repeat(max + 1)}))]);
    assert_eq!(
        sentinel::sources::parse_vector(&over).unwrap_err(),
        too_many("bytes in one label value", max + 1, max)
    );
    let alerts = serde_json::json!([{"labels": {"pod": "p".repeat(max + 1)},
        "startsAt": "2026-12-12T20:00:00Z"}]);
    assert_eq!(
        sentinel::sources::parse_alerts(alerts.to_string().as_bytes()).unwrap_err(),
        too_many("bytes in one label value", max + 1, max)
    );
}

#[test]
fn log_lines_keep_their_nanosecond_timestamps() {
    let body = streams_body(&[("1797107116489612176".to_owned(), "x".to_owned())]);
    let lines = sentinel::sources::parse_streams(&body).unwrap();
    assert_eq!(lines[0].timestamp_ns(), "1797107116489612176");
}

#[test]
fn a_response_holds_at_most_five_thousand_log_lines() {
    let max = sentinel::sources::LINES_MAX;
    let values = |count: usize| -> Vec<(String, String)> {
        (0..count).map(|index| (index.to_string(), "x".to_owned())).collect()
    };
    assert_eq!(sentinel::sources::parse_streams(&streams_body(&values(max))).unwrap().len(), max);
    assert_eq!(
        sentinel::sources::parse_streams(&streams_body(&values(max + 1))).unwrap_err(),
        too_many("log lines", max + 1, max)
    );
}

#[test]
fn long_log_lines_are_cut_at_sixty_four_kibibytes() {
    let exact = "a".repeat(SIXTY_FOUR_KIB);
    let longer = "b".repeat(SIXTY_FOUR_KIB + 1);
    let body = streams_body(&[("2".to_owned(), exact.clone()), ("1".to_owned(), longer)]);
    let lines = sentinel::sources::parse_streams(&body).unwrap();
    assert_eq!(lines[0].line(), exact);
    assert_eq!(lines[1].line(), "b".repeat(SIXTY_FOUR_KIB));
}

#[test]
fn a_cut_never_splits_a_character() {
    let line = format!("a{}", "é".repeat(SIXTY_FOUR_KIB));
    let lines = sentinel::sources::parse_streams(&streams_body(&[("1".to_owned(), line)])).unwrap();
    assert_eq!(lines[0].line().len(), SIXTY_FOUR_KIB - 1);
    assert!(lines[0].line().ends_with('é'));
}

#[test]
fn a_response_holds_at_most_five_thousand_alerts() {
    let max = sentinel::sources::ALERTS_MAX;
    let one = alert("active", "");
    let full = serde_json::Value::Array(vec![one.clone(); max]).to_string();
    assert_eq!(sentinel::sources::parse_alerts(full.as_bytes()).unwrap().len(), max);
    let over = serde_json::Value::Array(vec![one; max + 1]).to_string();
    assert_eq!(
        sentinel::sources::parse_alerts(over.as_bytes()).unwrap_err(),
        too_many("alerts", max + 1, max)
    );
}

#[test]
fn alert_states_and_generator_links_are_kept() {
    let body = serde_json::json!([
        alert("unprocessed", "https://grafana.example/alerting/x"),
        alert("suppressed", "http://grafana.local/x"),
        alert("active", "ftp://grafana.example/x"),
        alert("anything-else", "httpx://grafana.example/x"),
    ])
    .to_string();
    let alerts = sentinel::sources::parse_alerts(body.as_bytes()).unwrap();
    let seen: Vec<(sentinel::sources::AlertState, Option<&str>)> =
        alerts.iter().map(|alert| (alert.state(), alert.generator_url())).collect();
    assert_eq!(
        seen,
        [
            (
                sentinel::sources::AlertState::Unprocessed,
                Some("https://grafana.example/alerting/x")
            ),
            (sentinel::sources::AlertState::Suppressed, Some("http://grafana.local/x")),
            (sentinel::sources::AlertState::Active, None),
            (sentinel::sources::AlertState::Unknown, None),
        ]
    );
}

#[test]
fn a_grafana_is_recognised_by_its_health() {
    let health = br#"{"database":"ok","version":"13.3.1","commit":"abc"}"#;
    assert_eq!(sentinel::sources::parse_grafana_health(health).unwrap(), "ok");
    for other in [&b"<html>"[..], br#"{"status":"ok"}"#, b"[]"] {
        assert!(sentinel::sources::parse_grafana_health(other).is_err(), "{other:?}");
    }
}

#[test]
fn datasources_keep_their_uid_name_and_plugin_up_to_a_bound() {
    let listed = br#"[{"id":1,"uid":"loki","name":"Loki","type":"loki","url":"http://loki"}]"#;
    let found = sentinel::sources::parse_datasources(listed).unwrap();
    let expected = sentinel::sources::Datasource {
        uid: "loki".to_owned(),
        name: "Loki".to_owned(),
        plugin: "loki".to_owned(),
    };
    assert_eq!(found, [expected]);

    let one = serde_json::json!({"uid": "a", "type": "loki"});
    let max = sentinel::sources::DATASOURCES_MAX;
    let body = |count: usize| serde_json::to_vec(&vec![one.clone(); count]).unwrap();
    assert_eq!(sentinel::sources::parse_datasources(&body(max)).unwrap().len(), max);
    assert_eq!(
        sentinel::sources::parse_datasources(&body(max + 1)).unwrap_err(),
        too_many("datasources", max + 1, max)
    );
}

#[test]
fn a_token_only_reads_when_every_permission_it_holds_does() {
    let reach = |permissions: serde_json::Value| {
        sentinel::sources::parse_token_reach(&serde_json::to_vec(&permissions).unwrap()).unwrap()
    };
    assert_eq!(
        reach(serde_json::json!({"datasources:query": ["*"], "dashboards:read": ["*"]})),
        sentinel::sources::TokenReach::ReadsOnly
    );
    for change in ["dashboards:write", "users:create", "alert.rules:delete", "unheard-of"] {
        assert_eq!(
            reach(serde_json::json!({"dashboards:read": ["*"], change: ["*"]})),
            sentinel::sources::TokenReach::Changes,
            "{change}"
        );
    }
}

#[test]
fn label_values_parse_from_loki_prometheus_and_tempo() {
    let labels = |body: &[u8]| sentinel::sources::parse_label_values(body);
    assert_eq!(labels(br#"{"status":"success","data":["elo","api"]}"#).unwrap(), ["elo", "api"]);
    assert_eq!(labels(br#"{"status":"success"}"#).unwrap(), Vec::<String>::new());
    assert!(labels(br#"{"status":"error","error":"bad"}"#).is_err());

    let tempo = br#"{"tagValues":[{"type":"string","value":"elo"}],"metrics":{}}"#;
    assert_eq!(sentinel::sources::parse_tempo_tag_values(tempo).unwrap(), ["elo"]);
    assert_eq!(sentinel::sources::parse_tempo_tag_values(b"{}").unwrap(), Vec::<String>::new());

    let max = sentinel::sources::LABEL_VALUES_MAX;
    let body = serde_json::json!({"status": "success", "data": vec!["a"; max + 1]});
    assert_eq!(
        labels(&serde_json::to_vec(&body).unwrap()).unwrap_err(),
        too_many("label values", max + 1, max)
    );
}

#[test]
fn a_matrix_is_read_into_series_of_points() {
    let body = br#"{"status":"success","data":{"resultType":"matrix","result":[
        {"metric":{"job":"elo"},"values":[[1.5,"2"],[2.5,"NaN"],[3.5,"+Inf"]]}]}}"#;
    let series = sentinel::sources::parse_matrix(body).unwrap();
    assert_eq!(series.len(), 1);
    assert_eq!(series[0].labels["job"], "elo");
    assert_eq!(series[0].points[0], (1, 2.0));
    assert!(series[0].points[1].1.is_nan());
    assert_eq!(series[0].points[2].1, f64::INFINITY);
    let vector = br#"{"status":"success","data":{"resultType":"vector","result":[]}}"#;
    assert!(matches!(
        sentinel::sources::parse_matrix(vector),
        Err(sentinel::sources::SourceError::UnexpectedResult { .. })
    ));
}

#[test]
fn stream_lines_are_newest_first_and_name_only_their_service() {
    let body = br#"{"status":"success","data":{"resultType":"streams","result":[
        {"stream":{"service_name":"elo","pod":"a"},"values":[["1","old"],["3","new"]]},
        {"stream":{"pod":"b"},"values":[["2","middle"]]}]}}"#;
    let lines = sentinel::sources::parse_stream_lines(body).unwrap();
    let found: Vec<(i128, Option<&str>, &str)> = lines
        .iter()
        .map(|line| (line.at.unix_timestamp_nanos(), line.service.as_deref(), line.line.as_str()))
        .collect();
    assert_eq!(found, [(3, Some("elo"), "new"), (2, None, "middle"), (1, Some("elo"), "old")]);
}

#[test]
fn a_time_outside_the_clock_is_refused() {
    let refused = |error| matches!(error, sentinel::sources::SourceError::InvalidTime { .. });
    for at in ["-1", "18446744073709551616", "1.5", "now", ""] {
        let streams = serde_json::json!({"status": "success", "data": {
            "resultType": "streams", "result": [{"stream": {}, "values": [[at, "line"]]}]}});
        let streams = serde_json::to_vec(&streams).unwrap();
        assert!(refused(sentinel::sources::parse_stream_lines(&streams).unwrap_err()), "{at}");
        let spans = serde_json::json!({"traces": [{"traceID": "t", "spanSets": [{"spans": [
            {"spanID": "s", "startTimeUnixNano": at, "durationNanos": "1"}]}]}]});
        let spans = serde_json::to_vec(&spans).unwrap();
        assert!(refused(sentinel::sources::parse_spans(&spans).unwrap_err()), "{at}");
    }
    for at in [-1.0, 1e300] {
        let matrix = serde_json::json!({"status": "success", "data": {
            "resultType": "matrix", "result": [{"values": [[at, "1"]]}]}});
        let matrix = serde_json::to_vec(&matrix).unwrap();
        assert!(refused(sentinel::sources::parse_matrix(&matrix).unwrap_err()), "{at}");
    }
}

#[test]
fn series_labels_and_metric_types_are_read() {
    let series = sentinel::sources::parse_series_labels(
        br#"{"status":"success","data":[{"__name__":"up","job":"elo"}]}"#,
    );
    assert_eq!(series.unwrap()[0]["__name__"], "up");
    assert_eq!(
        sentinel::sources::parse_series_labels(br#"{"status":"success"}"#).unwrap().len(),
        0
    );
    assert!(sentinel::sources::parse_series_labels(br#"{"status":"error"}"#).is_err());
    let types = sentinel::sources::parse_metric_types(
        br#"{"status":"success","data":{"up":[{"type":"gauge","help":"h","unit":""}],"x":[]}}"#,
    );
    assert_eq!(types.unwrap().into_iter().collect::<Vec<_>>(), [("up".into(), "gauge".into())]);
}

#[test]
fn spans_are_read_without_what_their_trace_says_of_its_root() {
    let body = br#"{"traces":[{"traceID":"t1","rootServiceName":"hello","rootTraceName":"secret",
        "spanSets":[{"matched":3,"spans":[{"spanID":"s1","name":"child",
          "startTimeUnixNano":"5","durationNanos":"7","attributes":[
            {"key":"service.name","value":{"stringValue":"elo"}},
            {"key":"status","value":{"stringValue":"error"}},
            {"key":"http.status_code","value":{"intValue":500}}]}]}]}],"metrics":{}}"#;
    let found = sentinel::sources::parse_spans(body).unwrap();
    assert!(found.more_spans);
    assert_eq!(found.traces, 1);
    assert!(!format!("{found:?}").contains("secret"));
    let span = &found.spans[0];
    assert_eq!((span.service.as_str(), span.name.as_str()), ("elo", "child"));
    assert_eq!((span.started_at.unix_timestamp_nanos(), span.duration_ns), (5, 7));
    let attributes: Vec<(&str, &str)> =
        span.attributes.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    assert_eq!(attributes, [("http.status_code", "500"), ("status", "error")]);
}
