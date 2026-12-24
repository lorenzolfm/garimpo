#[cfg(test)]
mod tests {
    use proptest::strategy::Strategy as _;

    const PROMQL_SCOPE: &str = "job=~\"(?:(?:default|elo|elo-signet)/)?(?:elo|elo-signet)\"";
    const LOGQL_SCOPE: &str = "{namespace=\"default\", service_name=~\"elo|elo-signet\"}";
    const TRACEQL_SCOPE: &str =
        "{ ( resource.service.name = \"elo\" || resource.service.name = \"elo-signet\" )";
    const TRACEQL_END: &str = " } | select(name, status, kind, resource.service.name)";

    fn metrics() -> sentinel::scope::MetricsScope {
        sentinel::scope::MetricsScope::new(&["elo", "elo-signet"], &["elo", "default"]).unwrap()
    }

    fn logs() -> sentinel::scope::LogScope {
        sentinel::scope::LogScope::new("default", &["elo", "elo-signet"]).unwrap()
    }

    fn traces() -> sentinel::scope::TraceScope {
        sentinel::scope::TraceScope::new(&["elo", "elo-signet"]).unwrap()
    }

    const HOUR: u32 = 3_600;
    const WEEK: u32 = 7 * 24 * HOUR;

    fn promql(query: &str) -> Result<String, String> {
        metrics()
            .scope(query, HOUR)
            .map(|scoped| scoped.as_str().replace(PROMQL_SCOPE, "SCOPE"))
            .map_err(|refused| refused.to_string())
    }

    fn logql(pipeline: &str) -> Result<String, String> {
        logs()
            .scope(pipeline)
            .map(|scoped| scoped.as_str().strip_prefix(LOGQL_SCOPE).unwrap().trim().to_owned())
            .map_err(|refused| refused.to_string())
    }

    fn traceql(filter: &str) -> Result<String, String> {
        traces()
            .scope(filter)
            .map(|scoped| {
                let inner = scoped.as_str().strip_prefix(TRACEQL_SCOPE).unwrap();
                inner.strip_suffix(TRACEQL_END).unwrap().trim().to_owned()
            })
            .map_err(|refused| refused.to_string())
    }

    fn without_strings(text: &str) -> String {
        let mut out = String::new();
        let mut characters = text.chars();
        while let Some(character) = characters.next() {
            out.push(character);
            if character == '"' {
                loop {
                    match characters.next().expect("a scoped query closes its strings") {
                        '\\' => drop(characters.next()),
                        '"' => break,
                        _ => {},
                    }
                }
                out.push('"');
            }
        }
        out
    }

    #[test]
    fn every_promql_selector_gets_the_scope() {
        for (query, scoped) in [
            ("up", r#"{SCOPE, __name__="up"}"#),
            ("{}", "{SCOPE}"),
            (r#"up{job="hello"}"#, r#"{SCOPE, __name__="up", job="hello"}"#),
            (r#"{job=~".*", __name__!=''}"#, r#"{SCOPE, job=~".*", __name__!=""}"#),
            (
                r#"sum by (route) (rate(requests_total{code=~"5.."}[5m]))"#,
                concat!(
                    r#"sum by (route) (rate({SCOPE, __name__="requests_total", "#,
                    r#"code=~"5.."}[300000ms]))"#
                ),
            ),
            (
                "SUM(a) BY (x) / on(x) group_left(y) b or c",
                concat!(
                    r#"((sum by (x) ({SCOPE, __name__="a"})) / on (x) group_left (y) "#,
                    r#"({SCOPE, __name__="b"})) or ({SCOPE, __name__="c"})"#
                ),
            ),
            (
                "max_over_time(rate(a[5m])[1h:] offset 1d)",
                concat!(
                    r#"max_over_time((rate({SCOPE, __name__="a"}[300000ms]))"#,
                    "[3600000ms:60000ms] offset 86400000ms)"
                ),
            ),
            ("a offset 1h30m", r#"{SCOPE, __name__="a"} offset 5400000ms"#),
            ("a == bool 1", r#"({SCOPE, __name__="a"}) == bool (1)"#),
            ("-2 ^ 2", "-((2) ^ (2))"),
            ("2 ^ 3 ^ 2", "(2) ^ ((3) ^ (2))"),
            ("1 - 2 - 3 * 4", "((1) - (2)) - ((3) * (4))"),
            ("sum", r#"{SCOPE, __name__="sum"}"#),
            ("+Inf", "+(inf)"),
            (r#"{a="}) or {job=\"x\"}"}"#, r#"{SCOPE, a="}) or {job=\"x\"}"}"#),
            (r"{a=`\d`}", r#"{SCOPE, a="\\d"}"#),
        ] {
            assert_eq!(promql(query).as_deref(), Ok(scoped), "{query}");
        }
    }

    #[test]
    fn promql_that_could_leave_the_scope_is_refused() {
        let nested = format!("{}up{}", "(".repeat(40), ")".repeat(40));
        let long = format!("up{}", " ".repeat(sentinel::scope::QUERY_BYTES_MAX));
        let many = vec!["a"; 17].join(" + ");
        for (query, reason) in [
            ("", "expected an expression"),
            ("up # comment", "comments aren't allowed"),
            (r#"{a="b" or job="hello"}"#, "expected \"}\""),
            (r#"up} or {job="hello""#, "expected the end of the query"),
            (r#"{"up", job="hello"}"#, "expected a label name"),
            (r#"{a="b}"#, "a string isn't closed"),
            (r#"{a="\400"}"#, "an escape that isn't allowed"),
            (r#"{a="\xff"}"#, "an escape that isn't allowed"),
            (r#"{__tenant_id__="other"}"#, "is reserved"),
            ("info(up)", "\"info\" isn't allowed"),
            ("up @ 0", "the @ modifier isn't allowed"),
            ("up[5m] @ end()", "the @ modifier isn't allowed"),
            ("up offset -1h", "expected a duration"),
            ("rate(up[30d])", "over 14 days back"),
            ("rate(up[7d] offset 8d)", "over 14 days back"),
            ("max_over_time(up[7d:1s])", "over 11000 points"),
            ("m(a)", "\"m\" isn't allowed"),
            ("max_over_time(max_over_time(max_over_time(a[1h:])[1h:])[1h:])", "over 2 subqueries"),
            ("rate(a[5m])[5m]", "right after a selector"),
            ("0x10", "a decimal number"),
            (&nested, "over 32 deep"),
            (&long, "over 4096 bytes"),
            (&many, "over 16 selectors"),
        ] {
            let refused = promql(query).expect_err(query);
            assert!(refused.contains(reason), "{query}: {refused}");
        }
    }

    #[test]
    fn a_subquery_is_bounded_over_the_whole_window() {
        for (query, window_seconds, allowed) in [
            ("max_over_time(up[10s:1ms])", HOUR, false),
            ("max_over_time(up[1h:1s])", HOUR, true),
            ("max_over_time(up[1h:1s])", WEEK, false),
            ("max_over_time(up[1h:])", WEEK, true),
            ("max_over_time(max_over_time(up[10s:1s])[2h:1m])", HOUR, true),
            ("max_over_time(max_over_time(up[10s:1s])[3h:1m])", HOUR, false),
            ("1 + sum(max_over_time(up[10s:1ms]))", HOUR, false),
        ] {
            let scoped = metrics().scope(query, window_seconds);
            assert_eq!(scoped.is_ok(), allowed, "{query} over {window_seconds}s: {scoped:?}");
        }
    }

    #[test]
    fn control_characters_are_quoted_with_four_digits() {
        for (pipeline, scoped) in [
            (r#"|= "\x1b[31m""#, r#"|= "\u001b[31m""#),
            ("|= `\u{7}ab`", r#"|= "\u0007ab""#),
            (r#"|= "\u0085""#, r#"|= "\u0085""#),
            (r#"|= "\x00""#, r#"|= "\u0000""#),
        ] {
            assert_eq!(logql(pipeline).as_deref(), Ok(scoped), "{pipeline}");
        }
        assert_eq!(promql(r#"{a="\a"}"#).as_deref(), Ok(r#"{SCOPE, a="\u0007"}"#));
        assert_eq!(traceql(r#"name = "\a""#).as_deref(), Ok(r#"&& ( name = "\u0007" )"#));
    }

    #[test]
    fn a_log_pipeline_follows_the_stream_selector_garimpo_writes() {
        for (pipeline, scoped) in [
            ("", ""),
            (r#"|= "a" or `b` != "c""#, r#"|= "a" or "b" != "c""#),
            (
                r#"|~ "(?i)error" | json | level="error""#,
                r#"|~ "(?i)error" | json | level = "error""#,
            ),
            (
                r#"| logfmt --strict a="b.c", d | (status>=500 or took>1.5s) and x!=-1"#,
                r#"| logfmt --strict a = "b.c" , d | ( status >= 500 or took > 1.5s ) and x != -1"#,
            ),
            (r#"| pattern "<ip> <_>" | ip = ip("10.0.0.0/8")"#, {
                r#"| pattern "<ip> <_>" | ip = ip ( "10.0.0.0/8" )"#
            }),
            (r#"|= "} or {job=`x`}""#, r#"|= "} or {job=`x`}""#),
            ("| unpack | decolorize", "| unpack | decolorize"),
        ] {
            assert_eq!(logql(pipeline).as_deref(), Ok(scoped), "{pipeline}");
        }
        for (pipeline, reason) in [
            (r#"{job="hello"}"#, "garimpo writes the stream selector"),
            (r#"|= "a" or {job="hello"}"#, "a quoted string"),
            (r#"|= "a" } or {job="hello"}"#, "garimpo writes the stream selector"),
            (r#"|= "a" # {"#, "comments aren't allowed"),
            (r#"|= "a"[5m]"#, "garimpo writes the stream selector"),
            (r#"| line_format "{{.password}}""#, "\"line_format\" isn't allowed"),
            ("| label_format service_name=password", "\"label_format\" isn't allowed"),
            ("| unwrap bytes", "\"unwrap\" isn't allowed"),
            ("| newstage", "a comparison"),
            (r#"| a="b" ) or (c="d""#, "garimpo writes the stream selector"),
            (r#"|= "a"#, "a string isn't closed"),
        ] {
            let refused = logql(pipeline).expect_err(pipeline);
            assert!(refused.contains(reason), "{pipeline}: {refused}");
        }
    }

    #[test]
    fn a_saved_loki_selector_is_parsed_before_it_is_trusted() {
        let scope = sentinel::scope::LogScope::from_selector(r#"{app="elo", pod!="x"}"#).unwrap();
        assert_eq!(scope.scope("").unwrap().as_str(), r#"{app="elo", pod!="x"}"#);
        for selector in ["{}", r#"{app!="x"}"#, r#"{app=""}"#, r#"{a="b"} or {c="d"}"#, "{a}"] {
            assert!(sentinel::scope::LogScope::from_selector(selector).is_err(), "{selector}");
        }
    }

    #[test]
    fn a_span_filter_is_held_inside_the_service() {
        for (filter, scoped) in [
            ("", ""),
            ("status=error||name=`a`", r#"&& ( status = error || name = "a" )"#),
            (
                r#"(span.http.route =~ "/x.*" && duration>1.5s) || .db.system != nil"#,
                r#"&& ( ( span.http.route =~ "/x.*" && duration > 1.5s ) || .db.system != nil )"#,
            ),
            (r#"name = "} || { true""#, r#"&& ( name = "} || { true" )"#),
            ("true // x", "&& ( true / / "),
        ] {
            if filter.contains("//") {
                assert!(traceql(filter).is_err());
            } else {
                assert_eq!(traceql(filter).as_deref(), Ok(scoped), "{filter}");
            }
        }
        for (filter, reason) in [
            ("true) || (true", "no more closing parentheses"),
            ("(true", "a closing parenthesis"),
            ("true } || { true", "garimpo writes the braces"),
            ("true | count() > 1", "garimpo writes the braces"),
            ("parent.resource.service.name = \"hello\"", "isn't a field of the span itself"),
            ("rootServiceName = \"hello\"", "isn't a field of the span itself"),
            ("trace:rootName = \"x\"", "isn't a field of the span itself"),
            ("traceDuration > 1s", "isn't a field of the span itself"),
            ("span.parent:id = 1", "isn't a field of the span itself"),
        ] {
            let refused = traceql(filter).expect_err(filter);
            assert!(refused.contains(reason), "{filter}: {refused}");
        }
    }

    #[test]
    fn a_scope_without_a_service_is_refused() {
        assert!(sentinel::scope::MetricsScope::new(&[], &["elo"]).is_err());
        assert!(sentinel::scope::LogScope::new("default", &[]).is_err());
        assert!(sentinel::scope::TraceScope::new(&[""]).is_err());
    }

    #[test]
    fn a_dot_in_a_service_name_matches_only_a_dot() {
        let scope = sentinel::scope::MetricsScope::new(&["elo.api"], &[]).unwrap();
        assert_eq!(
            scope.everything().unwrap().as_str(),
            r#"{job=~"(?:(?:elo\\.api)/)?(?:elo\\.api)"}"#
        );
        let named = scope.metrics_named(&["a:b".to_owned(), "c".to_owned()]).unwrap();
        assert!(named.as_str().ends_with(r#", __name__=~"a\\:b|c"}"#), "{named:?}");
    }

    const FRAGMENTS: [&str; 62] = [
        "{",
        "}",
        "(",
        ")",
        "[",
        "]",
        "[5m]",
        "[1h:1m]",
        ",",
        "\"",
        "'",
        "`",
        "\\",
        "\\\"",
        "#",
        "# x\n",
        "//",
        "/*",
        "*/",
        "\n",
        " ",
        " or ",
        " and ",
        " unless ",
        " OR ",
        "|",
        "||",
        "&&",
        "|=",
        "|~",
        "!=",
        "=~",
        "=",
        "!",
        "-",
        "@",
        "@ 0",
        " offset 1h",
        ":",
        ".",
        "up",
        "sum(",
        "sum",
        " by (job)",
        "rate(",
        "info(",
        "job",
        "job=\"hello\"",
        "{job=\"hello\"}",
        "{job=~\".*\"}",
        "{a=\"b\" or job=\"hello\"}",
        "service_name=\"hello\"",
        "__name__",
        "resource.service.name",
        "parent.",
        "true",
        "status = error",
        "\"x\"",
        "`}`",
        "json",
        "line_format",
        "1",
    ];

    fn hostile() -> impl proptest::strategy::Strategy<Value = String> {
        let fragment = proptest::prop_oneof![
            8 => proptest::sample::select(FRAGMENTS.to_vec()).prop_map(str::to_owned),
            1 => "\\PC{0,4}",
        ];
        proptest::collection::vec(fragment, 0..14).prop_map(|parts| parts.concat())
    }

    fn selector() -> impl proptest::strategy::Strategy<Value = String> {
        let value = proptest::prop_oneof![
            proptest::sample::select(vec![
                "hello",
                ".*",
                "} or {job=`x`}",
                "\\\"} or {",
                "# x",
                "a\\\\",
                "\\n",
            ])
            .prop_map(|value| format!("\"{value}\"")),
            proptest::sample::select(vec!["hello", "\\", "} or {", "\"", "# x", "\n"])
                .prop_map(|value| format!("`{value}`")),
            proptest::sample::select(vec!["hello", "\"} or {\"", "\\'", "# x"])
                .prop_map(|value| format!("'{value}'")),
        ];
        let label = proptest::sample::select(vec!["job", "service_name", "__name__", "route"]);
        let op = proptest::sample::select(vec!["=", "!=", "=~", "!~", " = "]);
        let matcher =
            (label, op, value).prop_map(|(label, op, value)| format!("{label}{op}{value}"));
        let matchers = proptest::collection::vec(matcher, 0..3).prop_map(|all| all.join(" , "));
        let name = proptest::sample::select(vec!["", "up", "elo:rate", "Sum", "hello"]);
        (name, matchers).prop_map(|(name, matchers)| format!("{name}{{{matchers}}}"))
    }

    fn nested() -> impl proptest::strategy::Strategy<Value = String> {
        selector().prop_recursive(4, 12, 2, |inner| {
            let operator = proptest::sample::select(vec![
                " or ",
                " and ",
                " unless ",
                "+",
                " / ignoring(a) group_left () ",
                " == bool ",
                "^",
                "\nOR\n",
            ]);
            proptest::prop_oneof![
                (inner.clone(), operator, inner.clone())
                    .prop_map(|(left, operator, right)| format!("{left}{operator}{right}")),
                inner.clone().prop_map(|inner| format!("({inner})")),
                inner.clone().prop_map(|inner| format!("-{inner}")),
                inner.clone().prop_map(|inner| format!("({inner})[1h:5m] offset 5m")),
                inner.clone().prop_map(|inner| format!("sum without(a) ({inner})")),
                inner.clone().prop_map(|inner| format!("topk(3, {inner}) by (job)")),
                inner.prop_map(|inner| {
                    format!("label_replace({inner}, 'job', \"elo\", `job`, '.*')")
                }),
            ]
        })
    }

    fn assert_only_scoped_selectors(scoped: &str) {
        let code = without_strings(scoped);
        assert!(!code.contains(['#', '@', '\'', '`']), "{scoped}");
        let opened = scoped.matches(&format!("{{{PROMQL_SCOPE}")).count();
        assert!(opened >= code.matches('{').count(), "{scoped}");
        let scope = without_strings(PROMQL_SCOPE);
        assert_eq!(
            code.matches(&format!("{{{scope}")).count(),
            code.matches('{').count(),
            "{scoped}"
        );

        let mut outside = String::new();
        let mut inside = false;
        for character in code.chars() {
            match character {
                '{' => {
                    assert!(!inside, "{scoped}");
                    inside = true;
                },
                '}' => {
                    assert!(inside, "{scoped}");
                    inside = false;
                    outside.push(' ');
                },
                other if !inside => outside.push(other),
                _ => {},
            }
        }
        assert!(!inside, "{scoped}");
        let words = outside
            .split(|next: char| !(next.is_ascii_alphanumeric() || matches!(next, '_' | ':')))
            .filter(|word| word.starts_with(|first: char| first.is_ascii_alphabetic()));
        for word in words {
            let known = [
                "or",
                "and",
                "unless",
                "ignoring",
                "group_left",
                "bool",
                "offset",
                "sum",
                "without",
                "by",
                "topk",
                "label_replace",
                "rate",
                "a",
                "job",
                "up",
                "true",
                "json",
                "__name__",
            ];
            assert!(known.contains(&word), "{word} in {scoped}");
        }
    }

    proptest::proptest! {
        #[test]
        fn hostile_promql_never_holds_an_unscoped_selector(query in hostile()) {
            if let Ok(scoped) = metrics().scope(&query, HOUR) {
                assert_only_scoped_selectors(scoped.as_str());
            }
        }

        #[test]
        fn nested_promql_is_accepted_and_scoped_at_every_depth(query in nested()) {
            let scoped = match metrics().scope(&query, HOUR) {
                Err(refused) if refused.to_string().contains("over 2 subqueries") => return Ok(()),
                other => other.unwrap(),
            };
            assert_only_scoped_selectors(scoped.as_str());
            let selectors = without_strings(scoped.as_str()).matches('{').count();
            proptest::prop_assert!(selectors >= 1);
            let again = metrics().scope(scoped.as_str(), HOUR).unwrap();
            let repeated = format!("{PROMQL_SCOPE}, {PROMQL_SCOPE}");
            let again = again.as_str().replace(&repeated, PROMQL_SCOPE);
            proptest::prop_assert_eq!(again, scoped.as_str());
        }

        #[test]
        fn a_hostile_pipeline_never_opens_a_second_selector(pipeline in hostile()) {
            if let Ok(scoped) = logs().scope(&pipeline) {
                let stages = scoped.as_str().strip_prefix(LOGQL_SCOPE).unwrap();
                let code = without_strings(stages);
                let is_clean = !code.contains(['{', '}', '[', ']', '#', '`']);
                proptest::prop_assert!(is_clean, "{}", scoped.as_str());
                proptest::prop_assert!(code.is_empty() || code.starts_with([' ']));
            }
        }

        #[test]
        fn a_hostile_span_filter_never_closes_the_group_it_is_in(filter in hostile()) {
            if let Ok(scoped) = traces().scope(&filter) {
                let rest = scoped.as_str().strip_prefix(TRACEQL_SCOPE).unwrap();
                let code = without_strings(rest.strip_suffix(TRACEQL_END).unwrap());
                if code.is_empty() {
                    return Ok(());
                }
                let held = code.strip_prefix(" && ( ").unwrap().strip_suffix(')').unwrap();
                proptest::prop_assert!(!held.contains(['{', '}', '#', '`']), "{}", scoped.as_str());
                proptest::prop_assert!(!held.replace("||", "").contains('|'));
                let is_parent = |word: &str| word.starts_with("parent");
            proptest::prop_assert!(!held.split(' ').any(is_parent), "{}", scoped.as_str());
                let mut depth = 0_i32;
                for character in held.chars() {
                    depth += i32::from(character == '(') - i32::from(character == ')');
                    proptest::prop_assert!(depth >= 0, "{}", scoped.as_str());
                }
                proptest::prop_assert_eq!(depth, 0);
            }
        }
    }

    #[test]
    fn a_query_says_which_data_must_still_arrive_when_it_answers_nothing() {
        let reports = |query: &str| sentinel::scope::promql_reports(query).unwrap();
        for (query, expected) in [
            ("queue_length > 5", Some(r#"count({__name__="queue_length"})"#)),
            (
                r#"sum(rate(http_total{job="api",status=~"5.."}[5m])) / sum(rate(http_total[5m]))"#,
                Some(concat!(
                    r#"(count({__name__="http_total", job="api"}))"#,
                    r#" and on () (count({__name__="http_total"}))"#,
                )),
            ),
            (
                r#"a{x="1"} or b"#,
                Some(r#"(count({__name__="a", x="1"})) or on () (count({__name__="b"}))"#),
            ),
            (r#"absent(up{job="api"})"#, Some(r#"count({__name__="up", job="api"})"#)),
            ("vector(1)", None),
        ] {
            assert_eq!(reports(query).as_deref(), expected, "{query}");
        }
        assert!(sentinel::scope::promql_reports("queue_length >").is_err());

        let logs = |query: &str| sentinel::scope::logql_reports(query).unwrap();
        assert_eq!(
            logs(r#"sum by (app) (count_over_time({app="api", level="error"} |= "a{b" [30m]))"#)
                .as_deref(),
            Some(r#"sum(count_over_time({app="api"} [1800s]))"#)
        );
        assert_eq!(logs(r#"{level="error"}"#), None);
        assert!(sentinel::scope::logql_reports("no stream").is_err());

        let traces = sentinel::scope::traceql_reports;
        assert_eq!(
            traces(r#"{ resource.service.name="api" && status = error }"#).as_deref(),
            Some(r#"{ resource.service.name = "api" }"#)
        );
        assert_eq!(
            traces(r#"{ duration > 1s && resource.service.name =~ "api.*" }"#).as_deref(),
            Some(r#"{ resource.service.name =~ "api.*" }"#)
        );
        for blind in [r#"{ resource.service.name != "api" }"#, "{ status = error }"] {
            assert_eq!(traces(blind), None, "{blind}");
        }
    }

    #[test]
    fn the_lookback_is_the_furthest_that_a_query_reaches() {
        let hours = |hours: u64| std::time::Duration::from_secs(hours * 3_600);
        let back = |query: &str| sentinel::scope::promql_lookback(query).unwrap();
        assert_eq!(back("up"), hours(0));
        assert_eq!(back("rate(a_total[1h]) > rate(a_total[1h] offset 1d)"), hours(25));
        let logs =
            r#"sum(count_over_time({app="a"} [10m])) / sum(count_over_time({app="a"} [2h]))"#;
        assert_eq!(sentinel::scope::logql_lookback(logs), hours(2));
        assert_eq!(sentinel::scope::logql_lookback(r#"{app="a"}"#), hours(0));
        let half = r#"count_over_time({app="a"} |~ "[0-9]" [1h30m])"#;
        assert_eq!(sentinel::scope::logql_lookback(half), hours(3) / 2);
    }
}
