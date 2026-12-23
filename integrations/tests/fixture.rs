const CONFIG: &str = r#"
project = "shop"
reads = "Counts."

[postgres]
host = "postgres"
database = "shop"
user = "shop_loop"
password_file = "/run/secrets/password"

[[postgres.table]]
name = "games"
columns = ["state"]

[[query]]
name = "unfinished"
owner = "lorenzolfm"
asks = "Do games finish?"
sql = "SELECT count(*) AS n FROM games"
value = "n"
op = ">"
threshold = 1

[[query]]
name = "errors"
owner = "lorenzolfm"
asks = "Does it fail?"
promql = "sum by (route) (http_errors)"
op = ">"
threshold = 0.5

[[query]]
name = "panics"
owner = "lorenzolfm"
asks = "Does it panic?"
logql = "|= \"panicked\""
op = ">"
threshold = 1
"#;

#[cfg(test)]
mod tests {
    fn config() -> integrations::config::Config {
        integrations::config::parse(crate::CONFIG).unwrap()
    }

    fn case(query: &str, given: &str, fires: bool) -> String {
        format!("[[case]]\nquery = \"{query}\"\nwhen = \"w\"\n{given} = \"x\"\nfires = {fires}\n")
    }

    fn whole() -> String {
        let mut text = "project = \"shop\"\n".to_owned();
        for (query, given) in [("unfinished", "rows"), ("errors", "answer"), ("panics", "answer")] {
            text.push_str(&case(query, given, true));
            text.push_str(&case(query, given, false));
        }
        text
    }

    fn errors(input: &str) -> Vec<String> {
        let found = integrations::fixture::parse(&config(), input);
        found.err().unwrap_or_default().iter().map(ToString::to_string).collect()
    }

    #[test]
    fn every_saved_query_needs_a_case_that_fires_and_one_that_stays_quiet() {
        let parsed = integrations::fixture::parse(&config(), &whole()).unwrap();
        assert_eq!(parsed.cases().len(), 6);
        assert_eq!(
            errors("project = \"other\""),
            [
                "project must be \"shop\"",
                "\"unfinished\" has no case where it fires",
                "\"unfinished\" has no case where it stays quiet",
                "\"errors\" has no case where it fires",
                "\"errors\" has no case where it stays quiet",
                "\"panics\" has no case where it fires",
                "\"panics\" has no case where it stays quiet",
            ]
        );
        for (extra, expected) in [
            (case("missing", "rows", true), "no saved query is named \"missing\""),
            (
                case("unfinished", "answer", true),
                "\"unfinished\" is SQL, so its case \"w\" needs rows",
            ),
            (
                case("errors", "rows", true),
                "\"errors\" reads Grafana, so its case \"w\" needs answer",
            ),
        ] {
            assert_eq!(errors(&format!("{}{extra}", whole())), [expected]);
        }
    }

    #[test]
    fn a_recorded_answer_fires_on_the_last_finite_value_and_on_the_number_of_lines() {
        let config = config();
        let fires = |name: &str, answer: &serde_json::Value| {
            let query = config.query(name).unwrap();
            integrations::fixture::answer_fires(query, &answer.to_string())
        };
        let matrix = |values: serde_json::Value| {
            serde_json::json!({"status": "success", "data": {"resultType": "matrix", "result": [
                {"metric": {"route": "/pay"}, "values": values},
            ]}})
        };
        for (values, expected) in [
            (serde_json::json!([[1, "0.1"], [2, "0.9"]]), true),
            (serde_json::json!([[1, "0.9"], [2, "0.1"]]), false),
            (serde_json::json!([[1, "0.9"], [2, "NaN"]]), true),
        ] {
            assert_eq!(fires("errors", &matrix(values.clone())), Ok(expected), "{values}");
        }
        let lines = |count: usize| {
            let values: Vec<_> =
                (0..count).map(|at| serde_json::json!([at.to_string(), "x"])).collect();
            serde_json::json!({"status": "success", "data": {"resultType": "streams", "result": [
                {"stream": {"service_name": "shop"}, "values": values},
            ]}})
        };
        assert_eq!(fires("panics", &lines(2)), Ok(true));
        assert_eq!(fires("panics", &lines(1)), Ok(false));
        assert!(fires("errors", &serde_json::json!({"status": "error"})).is_err());
        assert!(fires("unfinished", &serde_json::json!({})).is_err());
    }
}
