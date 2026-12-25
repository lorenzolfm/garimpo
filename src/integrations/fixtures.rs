const ROLE: &str = "garimpo_fixture";
const CONNECT_MAX: std::time::Duration = std::time::Duration::from_secs(10);
const CASE_MAX: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tested {
    pub query: String,
    pub when: String,
    pub result: Result<(), String>,
}

pub fn load(
    directory: &std::path::Path,
    config: &integrations::config::Config,
) -> Result<Option<integrations::fixture::Fixtures>, Vec<super::LoadError>> {
    let path = directory.join("fixtures").join(format!("{}.toml", config.project()));
    let at = |reason: String| super::LoadError { path: path.clone(), reason };
    if config.queries().is_empty() && !path.exists() {
        return Ok(None);
    }
    let text = crate::files::read_bounded(&path, integrations::fixture::FIXTURES_BYTES_MAX)
        .map_err(|error| vec![at(error.to_string())])?;
    integrations::fixture::parse(config, &text)
        .map(Some)
        .map_err(|errors| errors.iter().map(|error| at(error.to_string())).collect())
}

fn compared(expected: bool, fired: Result<bool, String>) -> Result<(), String> {
    match (expected, fired?) {
        (true, false) => Err("stayed quiet, and should fire".to_owned()),
        (false, true) => Err("fired, and should stay quiet".to_owned()),
        (true, true) | (false, false) => Ok(()),
    }
}

pub async fn run(
    config: &integrations::config::Config,
    fixtures: &integrations::fixture::Fixtures,
    scratch: Option<&tokio_postgres::Config>,
) -> Vec<Tested> {
    let mut tested = Vec::new();
    for case in fixtures.cases() {
        let query = config
            .query(&case.query)
            .unwrap_or_else(|| unreachable!("a parsed case names a saved query"));
        let fired = match (&case.given, scratch) {
            (integrations::fixture::Given::Answer(answer), _) => {
                integrations::fixture::answer_fires(query, answer)
                    .map_err(|error| error.to_string())
            },
            (integrations::fixture::Given::Rows(_), None) => continue,
            (integrations::fixture::Given::Rows(rows), Some(scratch)) => {
                let running = fires_on_rows(config, query, fixtures.schema(), rows, scratch);
                match tokio::time::timeout(CASE_MAX, running).await {
                    Ok(fired) => fired,
                    Err(_) => Err("took too long".to_owned()),
                }
            },
        };
        tested.push(Tested {
            query: case.query.clone(),
            when: case.when.clone(),
            result: compared(case.fires, fired),
        });
    }
    tested
}

fn said(error: &tokio_postgres::Error) -> String {
    error.as_db_error().map_or_else(
        || error.to_string(),
        |found| format!("{} ({})", found.message(), found.code().code()),
    )
}

async fn fires_on_rows(
    config: &integrations::config::Config,
    query: &integrations::config::SavedQuery,
    schema: &str,
    rows: &str,
    scratch: &tokio_postgres::Config,
) -> Result<bool, String> {
    let mut scratch = scratch.clone();
    scratch.connect_timeout(CONNECT_MAX);
    let (client, connection) = scratch
        .connect(tokio_postgres::NoTls)
        .await
        .map_err(|error| format!("the scratch database: {}", said(&error)))?;
    let connection = std::pin::pin!(connection);
    tokio::select! {
        fired = in_a_transaction(&client, config, query, schema, rows) => fired,
        ended = connection => Err(match ended {
            Ok(()) => "the scratch database closed the connection".to_owned(),
            Err(error) => format!("the scratch database: {}", said(&error)),
        }),
    }
}

async fn in_a_transaction(
    client: &tokio_postgres::Client,
    config: &integrations::config::Config,
    query: &integrations::config::SavedQuery,
    schema: &str,
    rows: &str,
) -> Result<bool, String> {
    let (Some(postgres), integrations::config::Ask::Sql { sql, value, shown }) =
        (config.postgres(), query.ask())
    else {
        return Err("isn't SQL".to_owned());
    };
    let step = async |what: &str, sql: &str| {
        client.batch_execute(sql).await.map_err(|error| format!("{what}: {}", said(&error)))
    };
    step("begin", "BEGIN ISOLATION LEVEL REPEATABLE READ; SET LOCAL TimeZone = 'UTC'").await?;
    step("schema", schema).await?;
    step("rows", rows).await?;
    step("role", &format!("CREATE ROLE {ROLE}")).await?;
    for table in postgres.tables() {
        let name = format!("{}.{}", table.schema(), table.name());
        let exists = client
            .query_one("SELECT to_regclass($1) IS NOT NULL", &[&name])
            .await
            .map_err(|error| said(&error))?
            .get(0);
        if exists {
            let columns = table.columns().join(", ");
            let grant = format!(
                "GRANT USAGE ON SCHEMA {} TO {ROLE}; GRANT SELECT ({columns}) ON {name} TO {ROLE}",
                table.schema(),
            );
            step(&format!("the columns of {name}"), &grant).await?;
        }
    }
    for function in postgres.functions() {
        let (schema, _) = function
            .split_once('.')
            .unwrap_or_else(|| unreachable!("a parsed function is schema.name: {function:?}"));
        let grant = format!(
            "GRANT USAGE ON SCHEMA {schema} TO {ROLE};
             GRANT EXECUTE ON FUNCTION {function} TO {ROLE}"
        );
        step(&format!("the function {function}"), &grant).await?;
    }
    let read_only = format!("SET LOCAL ROLE {ROLE}; SET TRANSACTION READ ONLY");
    step("role", &read_only).await?;
    let ask = features::integrations::DatabaseAsk { sql, shown };
    let answer = super::postgres::checked(client, postgres, ask)
        .await
        .map_err(|unread| unread.to_string())?;
    let rows = &answer.rows;
    let breaching = integrations::answer::breaching_rows(rows, value, query.threshold())
        .map_err(|error| error.to_string())?;
    Ok(!breaching.is_empty())
}
