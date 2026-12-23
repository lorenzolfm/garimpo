const POSTGRES: &str = r#"
project = "shop"
reads = "Counts."

[postgres]
host = "postgres"
database = "shop"
user = "shop_loop"
password_file = "/run/secrets/password"

[[postgres.table]]
name = "games"
columns = ["id", "state", "player"]
shown = ["state"]
"#;

fn above(value: f64) -> integrations::config::Threshold {
    integrations::config::Threshold { comparison: sentinel::config::Comparison::Above, value }
}

fn cells(row: &[&str]) -> Vec<Option<String>> {
    row.iter().map(|cell| Some((*cell).to_owned())).collect()
}

#[test]
fn a_stored_value_shows_only_if_the_file_says_so_and_a_computed_number_always_does() {
    let config = integrations::config::parse(POSTGRES).unwrap();
    let postgres = config.postgres().unwrap();
    let column = |column: &'static str| integrations::answer::Origin::Column {
        schema: "public",
        table: "games",
        column,
    };
    let computed = integrations::answer::Origin::Computed;
    let number = integrations::answer::Kind::Number;
    let text = integrations::answer::Kind::Other;
    let shown = integrations::answer::Showing::Shown;
    let masked = integrations::answer::Showing::Masked;
    let reviewed = ["label".to_owned()];
    for (kind, origin, name, expected) in [
        (text, column("state"), "state", shown),
        (number, column("id"), "id", masked),
        (text, column("player"), "player", masked),
        (text, column("player"), "state", masked),
        (number, computed, "games", shown),
        (integrations::answer::Kind::Boolean, computed, "any", shown),
        (integrations::answer::Kind::Time, computed, "newest", shown),
        (text, computed, "names", masked),
        (text, computed, "label", shown),
        (text, column("player"), "label", shown),
    ] {
        let found = integrations::answer::showing(postgres, &reviewed, name, kind, origin);
        assert_eq!(found, expected, "{name} {origin:?}");
    }
}

#[test]
fn rows_are_masked_redacted_clipped_and_cut() {
    let columns = || {
        vec![
            ("note".to_owned(), integrations::answer::Showing::Shown),
            ("player".to_owned(), integrations::answer::Showing::Masked),
        ]
    };
    let long = "é".repeat(integrations::answer::CELL_CHARS_MAX + 1);
    let found =
        vec![cells(&["password=hunter2", "ana"]), vec![Some(long), None], cells(&["third", "bia"])];
    let rows = integrations::answer::shape(columns(), found, 2);
    assert_eq!(rows.columns, ["note", "player"]);
    assert_eq!(rows.masked, ["player"]);
    assert_eq!(rows.rows[0], cells(&["password=[REDACTED]", "[MASKED]"]));
    assert_eq!(rows.rows[1][1], None);
    let clipped = rows.rows[1][0].as_ref().unwrap();
    assert_eq!(clipped.chars().count(), integrations::answer::CELL_CHARS_MAX + 1);
    assert!(clipped.ends_with('…'));
    assert_eq!((rows.rows.len(), rows.redacted, rows.cut), (2, 1, true));

    let wide = "x ".repeat(100);
    let many = vec![cells(&[&wide, "ana"]); 500];
    let rows = integrations::answer::shape(columns(), many, 500);
    assert!(rows.cut && rows.bytes <= integrations::answer::RESULT_BYTES_MAX);
    assert!(rows.rows.len() > 300, "{}", rows.rows.len());
}

#[test]
fn a_threshold_compares_numbers_and_ignores_what_has_no_value() {
    let shown = |name: &str| (name.to_owned(), integrations::answer::Showing::Shown);
    let found = vec![cells(&["a", "3"]), cells(&["b", "11.5"]), vec![Some("c".to_owned()), None]];
    let rows = integrations::answer::shape(vec![shown("route"), shown("n")], found, 10);
    let breaching = |column: &str| integrations::answer::breaching_rows(&rows, column, above(3.0));
    assert_eq!(breaching("n"), Ok(vec![1]));
    assert_eq!(breaching("route"), Err(integrations::answer::NoValueColumn));
    assert_eq!(breaching("missing"), Err(integrations::answer::NoValueColumn));
    let latest = [Some(1.0), None, Some(4.0)];
    assert_eq!(integrations::answer::breaching_series(latest, above(3.0)), [2]);
    assert!(integrations::answer::breaching_lines(4, above(3.0)));
    assert!(!integrations::answer::breaching_lines(3, above(3.0)));
}
