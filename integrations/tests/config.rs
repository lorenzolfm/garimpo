const FULL: &str = r#"
project = "shop"
reads = "Counts of games and payments, never who played."

[postgres]
host = "postgres.default.svc"
database = "shop"
user = "shop_loop"
password_file = "/run/secrets/shop-loop/password"
functions = ["loops.statements"]

[[postgres.table]]
name = "games"
columns = ["id", "state", "started_at"]
shown = ["state"]

[[postgres.table]]
name = "loops.payments"
columns = ["amount"]

[postgres.budget]
rows = 50

[github]
reads = ["issues", "files"]
files = ["README.md", "docs/"]

[site]
url = "https://shop.example.com"
paths = ["/", "/pricing"]

[site.audit]
api_key_file = "/run/secrets/pagespeed/key"

[[query]]
name = "unfinished-games"
owner = "lorenzolfm"
asks = "Do games that start also finish?"
sql = "SELECT count(*) AS unfinished FROM games WHERE state = 'started'"
value = "unfinished"
op = ">"
threshold = 10

[[query]]
name = "errors"
owner = "lorenzolfm"
asks = "Which routes fail?"
promql = "sum by (route) (rate(http_errors_total[5m]))"
window_minutes = 30
op = ">="
threshold = 0.05

[[query]]
name = "panics"
owner = "lorenzolfm"
asks = "Did it panic?"
logql = "|= \"panicked\""
op = ">"
threshold = 0
"#;

fn errors(input: &str) -> Vec<String> {
    integrations::config::parse(input)
        .err()
        .map_or_else(Vec::new, |error| error.errors().iter().map(ToString::to_string).collect())
}

#[test]
fn a_full_file_keeps_its_scope_and_fills_in_the_budgets() {
    let config = integrations::config::parse(FULL).unwrap();
    assert_eq!(config.project(), "shop");
    let postgres = config.postgres().unwrap();
    assert_eq!(
        postgres.budget(),
        integrations::config::DatabaseBudget {
            rows: 50,
            seconds: 5,
            cost: 1_000_000,
            reads_per_day: 200
        }
    );
    assert_eq!(postgres.port(), 5_432);
    assert_eq!(postgres.functions(), ["loops.statements"]);
    assert!(postgres.may_read("public", "games", "started_at"));
    assert!(postgres.may_read("loops", "payments", "amount"));
    assert!(!postgres.may_read("public", "payments", "amount"));
    assert!(!postgres.may_read("public", "games", "player"));
    assert!(postgres.shows("public", "games", "state"));
    assert!(!postgres.shows("public", "games", "id"));

    let site = config.site().unwrap();
    assert_eq!(site.audit().unwrap().audits_per_day(), 10);
    let thresholds: Vec<String> =
        config.queries().iter().map(|query| query.threshold().to_string()).collect();
    assert_eq!(thresholds.len(), 3);
    assert!(config.query("errors").unwrap().threshold().breaches(0.05));
    assert!(!config.query("panics").unwrap().threshold().breaches(0.0));
    assert_eq!(config.query("missing"), None);
}

#[test]
fn github_files_and_site_paths_are_exact_or_a_folder() {
    let config = integrations::config::parse(FULL).unwrap();
    let github = config.github().unwrap();
    for (path, allowed) in [
        ("README.md", true),
        ("docs/mcp.md", true),
        ("docs/deep/er.md", true),
        ("README.md.bak", false),
        ("docs", false),
        ("docs/../.env", false),
        ("/docs/mcp.md", false),
        ("docs//mcp.md", false),
        ("docs/a?ref=main", false),
        (".env", false),
    ] {
        assert_eq!(github.allows_file(path), allowed, "{path}");
    }
    assert!(github.may_read(integrations::config::GithubRead::Issues));
    assert!(!github.may_read(integrations::config::GithubRead::Releases));

    let everything = FULL.replace("reads = [\"issues\", \"files\"]", "reads = [\"issues\"]");
    let everything = everything.replace("files = [\"README.md\", \"docs/\"]", "");
    let config = integrations::config::parse(&everything).unwrap();
    assert!(!config.github().unwrap().allows_file("README.md"));
    let site = config.site().unwrap();
    for (path, allowed) in [
        ("/", true),
        ("/pricing", true),
        ("/pricing?plan=pro", true),
        ("/?ref=home", true),
        ("/pricing/old", false),
        ("/customers/1", false),
        ("//evil.example.com/", false),
        ("/a/../admin", false),
        ("/%2e%2e/admin", false),
        ("/a%2Fb", false),
        ("/a#b", false),
        ("/a b", false),
        ("pricing", false),
        ("https://evil.example.com/", false),
    ] {
        assert_eq!(site.allows(path), allowed, "{path}");
    }
    let narrow = FULL.replace("paths = [\"/\", \"/pricing\"]", "paths = [\"/blog/\", \"/about\"]");
    let config = integrations::config::parse(&narrow).unwrap();
    let site = config.site().unwrap();
    for (path, allowed) in
        [("/blog/one", true), ("/blog", false), ("/about/us", false), ("/", false)]
    {
        assert_eq!(site.allows(path), allowed, "{path}");
    }
    let every = FULL.replace("paths = [\"/\", \"/pricing\"]\n", "");
    let config = integrations::config::parse(&every).unwrap();
    let site = config.site().unwrap();
    assert_eq!(*site.pages(), integrations::config::Pages::Every);
    for (path, allowed) in [("/", true), ("/customers/1", true), ("/a/../admin", false)] {
        assert_eq!(site.allows(path), allowed, "{path}");
    }
    let statement = integrations::statement::lines(&config).concat();
    assert!(
        statement.contains("every public page of https://shop.example.com, without signing in"),
        "{statement}"
    );
}

#[test]
fn each_mistake_is_named_with_its_place() {
    for (from, to, expected) in [
        ("project = \"shop\"", "project = \"Shop\"", "project: must be a project slug"),
        ("host = \"postgres.default.svc\"", "host = \"a/b\"", "postgres.host: must be a host"),
        (
            "\"/run/secrets/shop-loop/password\"",
            "\"hunter2\"",
            "postgres.password_file: must be the absolute path",
        ),
        ("\"loops.statements\"", "\"statements\"", "isn't a function's schema.name"),
        ("name = \"games\"", "name = \"pg_catalog.pg_class\"", "must not be a system schema"),
        ("columns = [\"amount\"]", "columns = []", "postgres.table[1].columns: must name each"),
        ("columns = [\"amount\"]", "columns = [\"*\"]", "must be a lowercase SQL identifier"),
        ("shown = [\"state\"]", "shown = [\"player\"]", "\"player\" is not one of the columns"),
        ("name = \"loops.payments\"", "name = \"games\"", "\"public.games\" is repeated"),
        ("rows = 50", "rows = 501", "postgres.budget.rows: 501 is outside 1..=500"),
        ("rows = 50", "seconds = 0", "postgres.budget.seconds: 0 is outside 1..=30"),
        ("reads = [\"issues\", \"files\"]", "reads = [\"issues\"]", "github.files: must name"),
        ("\"docs/\"", "\"../secrets/\"", "github.files: must not contain"),
        ("https://shop", "http://shop", "site.url: must use https"),
        ("shop.example.com", "shop.example.com/a", "site.url: must be a scheme and a host"),
        ("shop.example.com", "shop.example.com:0", "site.url: must have a port in 1..=65535"),
        ("shop.example.com", "shop.example.com:https", "site.url: must have a port"),
        ("\"/pricing\"", "\"/pricing?a=1\"", "site.paths: must not have a query string"),
        ("paths = [\"/\", \"/pricing\"]", "paths = []", "site.paths: must name a page"),
        ("name = \"errors\"", "name = \"panics\"", "query: \"panics\" is repeated"),
        ("value = \"unfinished\"", "", "query[0]: sql needs value"),
        ("value = \"unfinished\"", "value = \"unfinished\"\nwindow_minutes = 5", "window_minutes"),
        ("window_minutes = 30", "value = \"route\"", "query[1]: value and shown are for sql"),
        ("rate(http_errors_total[5m])", "rate(http_errors_total[5m]", "query[1].promql"),
        ("|= \\\"panicked\\\"", "{app=\\\"other\\\"}", "query[2].logql"),
        ("threshold = 0\n", "threshold = 200\n", "query[2].threshold: must be in 0..200"),
        ("threshold = 10", "threshold = nan", "query[0].threshold: must be finite"),
    ] {
        assert!(FULL.contains(from), "{from}");
        let found = errors(&FULL.replacen(from, to, 1));
        assert!(found.iter().any(|error| error.contains(expected)), "{to}: {found:?}");
    }
}

#[test]
fn every_mistake_is_reported_at_once_and_unknown_keys_are_refused() {
    let input =
        FULL.replacen("rows = 50", "rows = 0", 1).replacen("https://shop", "http://shop", 1);
    assert_eq!(errors(&input).len(), 2);
    let input = FULL.replacen("user = ", "password = \"hunter2\"\nuser = ", 1);
    let found = errors(&input);
    assert!(found[0].contains("unknown field `password`"), "{found:?}");
    assert!(!found[0].contains("hunter2"), "{found:?}");
    let without = "project = \"shop\"\nreads = \"Nothing.\"\n[[query]]\nname = \"a\"\n\
        owner = \"b\"\nasks = \"c\"\nsql = \"SELECT 1 AS n\"\nvalue = \"n\"\nop = \">\"\n\
        threshold = 0";
    assert_eq!(errors(without), ["query: sql needs a [postgres] table"]);
    let large = " ".repeat(integrations::config::CONFIG_BYTES_MAX + 1);
    assert_eq!(errors(&large).len(), 1);
}

#[test]
fn the_statement_says_what_may_be_read_and_never_where_a_secret_is() {
    let config = integrations::config::parse(FULL).unwrap();
    let lines = integrations::statement::lines(&config);
    assert_eq!(
        lines,
        [
            "Postgres: database shop as role shop_loop, read-only. A query returns at most 50 \
             rows, runs for at most 5 s and may cost at most 1000000 by the planner's estimate. \
             200 queries a day.",
            "public.games (id, state, started_at; values shown: state)",
            "loops.payments (amount; values only through aggregates)",
            "Functions that read with their owner's rights: loops.statements",
            "GitHub: issues, files of the project's repository. Files: README.md, docs/. 200 \
             reads a day.",
            "Website: the public pages /, /pricing of https://shop.example.com, without signing \
             in. 200 pages a day.",
            "Website audit: Google PageSpeed Insights runs Lighthouse and axe on the same pages \
             and takes a screenshot. 10 audits a day.",
        ]
    );
}
