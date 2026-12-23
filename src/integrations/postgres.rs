use futures_core::Stream as _;
use tokio::io::AsyncReadExt as _;

const CONNECT_MAX: std::time::Duration = std::time::Duration::from_secs(5);
const SESSION_END_POLL: std::time::Duration = std::time::Duration::from_millis(100);
const SESSION_END_POLLS_MAX: u32 = 30;
pub(super) const OVERHEAD_MAX: std::time::Duration = std::time::Duration::from_secs(15);
pub(super) const TURN_WAIT_MAX: std::time::Duration = std::time::Duration::from_secs(60);
const PASSWORD_BYTES_MAX: u64 = 4_096;
const READABLE_COLUMNS_MAX: usize = 20_000;
const NAMED_MAX: usize = 10;
const RAW_BYTES_MAX: usize = 1024 * 1024;
const RAW_CELL_CHARS_MAX: usize = 1_024;

const _: () = assert!(integrations::answer::CELL_CHARS_MAX < RAW_CELL_CHARS_MAX);
const _: () = assert!(integrations::answer::RESULT_BYTES_MAX < RAW_BYTES_MAX);

const EXCESS_SQL: &str = "
WITH me AS (
  SELECT * FROM pg_catalog.pg_roles WHERE rolname = current_user
), relations AS (
  SELECT c.oid, n.nspname || '.' || c.relname AS name
    FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
   WHERE c.relkind IN ('r', 'v', 'm', 'f', 'p')
     AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
     AND has_schema_privilege(n.oid, 'USAGE')
), functions AS (
  SELECT p.oid, p.prosecdef, p.prorettype, n.nspname || '.' || p.proname AS name
    FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
   WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
     AND has_schema_privilege(n.oid, 'USAGE')
     AND has_function_privilege(p.oid, 'EXECUTE')
)
SELECT 'has ' || held.attribute AS excess
  FROM me, LATERAL (VALUES
    ('SUPERUSER', rolsuper), ('BYPASSRLS', rolbypassrls), ('CREATEROLE', rolcreaterole),
    ('CREATEDB', rolcreatedb), ('REPLICATION', rolreplication)
  ) AS held (attribute, granted)
 WHERE held.granted
UNION ALL
SELECT 'is a member of ' || pg_get_userbyid(m.roleid)
  FROM pg_catalog.pg_auth_members m JOIN me ON me.oid = m.member
UNION ALL
SELECT 'can change ' || name FROM relations
 WHERE has_table_privilege(oid, 'INSERT, UPDATE, DELETE, TRUNCATE')
    OR has_any_column_privilege(oid, 'INSERT, UPDATE')
UNION ALL
SELECT 'can create in the schema ' || nspname FROM pg_catalog.pg_namespace
 WHERE nspname !~ '^pg_' AND has_schema_privilege(oid, 'CREATE')
UNION ALL
SELECT 'can call the SECURITY DEFINER function ' || name FROM functions
 WHERE prosecdef
   AND prorettype NOT IN ('trigger'::regtype, 'event_trigger'::regtype)
   AND name <> ALL ($1::text[])
UNION ALL
SELECT 'can call the extension ' || e.extname
  FROM pg_catalog.pg_extension e
 WHERE e.extname IN ('adminpack', 'dblink', 'http', 'pg_net')
   AND EXISTS (
     SELECT FROM pg_catalog.pg_depend d JOIN functions f ON f.oid = d.objid
      WHERE d.classid = 'pg_catalog.pg_proc'::regclass
        AND d.refclassid = 'pg_catalog.pg_extension'::regclass
        AND d.refobjid = e.oid
   )
LIMIT 100";

const READABLE_SQL: &str = "
SELECT c.oid, a.attnum, n.nspname::text, c.relname::text, a.attname::text
  FROM pg_catalog.pg_attribute a
  JOIN pg_catalog.pg_class c ON c.oid = a.attrelid
  JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
 WHERE c.relkind IN ('r', 'v', 'm', 'f', 'p')
   AND a.attnum > 0
   AND NOT a.attisdropped
   AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
   AND has_schema_privilege(n.oid, 'USAGE')
   AND has_column_privilege(c.oid, a.attnum, 'SELECT')
   AND NOT EXISTS (
     SELECT FROM pg_catalog.pg_depend d JOIN pg_catalog.pg_extension e ON e.oid = d.refobjid
      WHERE d.classid = 'pg_catalog.pg_class'::regclass
        AND d.objid = c.oid
        AND d.refclassid = 'pg_catalog.pg_extension'::regclass
        AND e.extname = 'pg_stat_statements'
   )
 LIMIT 20001";

struct Readable {
    schema: String,
    table: String,
    column: String,
}

type ReadableColumns = std::collections::BTreeMap<(u32, i16), Readable>;

#[derive(Default)]
pub(super) struct Turns {
    by_role: std::sync::Mutex<
        std::collections::BTreeMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>,
    >,
}

impl Turns {
    fn of(
        &self,
        postgres: &integrations::config::Postgres,
    ) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        let key = format!(
            "{}@{}:{}/{}",
            postgres.user(),
            postgres.host(),
            postgres.port(),
            postgres.database()
        );
        let mut by_role = self.by_role.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        std::sync::Arc::clone(by_role.entry(key).or_default())
    }

    pub(super) async fn read(
        &self,
        postgres: &integrations::config::Postgres,
        ask: features::integrations::DatabaseAsk<'_>,
    ) -> Result<features::integrations::DatabaseAnswer, features::integrations::Unread> {
        let turn = self.of(postgres);
        let held = tokio::time::timeout(TURN_WAIT_MAX, turn.lock())
            .await
            .map_err(|_| super::failed("the database is busy with this project's other queries"))?;
        let seconds = u64::from(postgres.budget().seconds);
        let patience = std::time::Duration::from_secs(seconds) + OVERHEAD_MAX;
        let read = tokio::time::timeout(patience, read(postgres, ask))
            .await
            .map_err(|_| super::failed("the database didn't answer in time"))?;
        drop(held);
        read
    }
}

async fn password(
    path: &std::path::Path,
) -> Result<zeroize::Zeroizing<String>, features::integrations::Unread> {
    let unreadable = |error: &dyn std::fmt::Display| {
        tracing::warn!(path = %path.display(), %error, "an integration's password can't be read");
        super::failed("the database's password file can't be read")
    };
    let file = tokio::fs::File::open(path).await.map_err(|error| unreadable(&error))?;
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    let read = file.take(PASSWORD_BYTES_MAX + 1).read_to_end(&mut bytes).await;
    let count = read.map_err(|error| unreadable(&error))?;
    if count == 0 || u64::try_from(count).is_ok_and(|count| count > PASSWORD_BYTES_MAX) {
        return Err(unreadable(&"it is empty or too large"));
    }
    let text = std::str::from_utf8(&bytes).map_err(|error| unreadable(&error))?;
    Ok(zeroize::Zeroizing::new(text.trim_end_matches(['\r', '\n']).to_owned()))
}

async fn private_address(
    postgres: &integrations::config::Postgres,
) -> Result<std::net::IpAddr, features::integrations::Unread> {
    let target = (postgres.host(), postgres.port());
    let found = tokio::time::timeout(CONNECT_MAX, tokio::net::lookup_host(target)).await;
    let Ok(Ok(addresses)) = found else {
        return Err(super::failed("the database's host name doesn't resolve"));
    };
    let addresses: Vec<std::net::IpAddr> = addresses.map(|address| address.ip()).collect();
    if addresses.iter().any(|address| !crate::github::client::is_private(*address)) {
        return Err(super::refused(
            "the database's host is public, and garimpo reads databases without TLS",
        ));
    }
    addresses
        .first()
        .copied()
        .ok_or_else(|| super::failed("the database's host name has no address"))
}

fn unread(error: &tokio_postgres::Error) -> features::integrations::Unread {
    let Some(found) = error.as_db_error() else {
        tracing::warn!(%error, "a project's database failed");
        return super::failed("the connection to the database failed");
    };
    let code = found.code().code();
    if code == tokio_postgres::error::SqlState::QUERY_CANCELED.code() {
        return super::refused("the query ran for longer than its budget of seconds");
    }
    if code == tokio_postgres::error::SqlState::TOO_MANY_CONNECTIONS.code() {
        return super::failed("the role has no connection left");
    }
    if code.starts_with("28") {
        return super::failed("the database refused the role or its password");
    }
    super::refused(format!("the query failed with SQLSTATE {code}"))
}

fn rejected(
    error: &tokio_postgres::Error,
    quotes_no_row: impl Fn(&str) -> bool,
) -> features::integrations::Unread {
    match error.as_db_error() {
        Some(found) if quotes_no_row(found.code().code()) => {
            let message = sentinel::redact::redact(found.message()).text;
            let code = found.code().code();
            super::refused(format!("Postgres rejected the query: {message} ({code})"))
        },
        _ => unread(error),
    }
}

fn unparsed(error: &tokio_postgres::Error) -> features::integrations::Unread {
    rejected(error, |code| code.starts_with("42"))
}

fn unplanned(error: &tokio_postgres::Error) -> features::integrations::Unread {
    let denied = tokio_postgres::error::SqlState::INSUFFICIENT_PRIVILEGE;
    rejected(error, |code| code == denied.code())
}

async fn connect(
    config: &tokio_postgres::Config,
) -> Result<
    (
        tokio_postgres::Client,
        tokio_postgres::Connection<tokio_postgres::Socket, tokio_postgres::tls::NoTlsStream>,
    ),
    tokio_postgres::Error,
> {
    for _ in 0..SESSION_END_POLLS_MAX {
        match config.connect(tokio_postgres::NoTls).await {
            Err(error)
                if error.code() == Some(&tokio_postgres::error::SqlState::TOO_MANY_CONNECTIONS) =>
            {
                tokio::time::sleep(SESSION_END_POLL).await;
            },
            connected => return connected,
        }
    }
    config.connect(tokio_postgres::NoTls).await
}

async fn read(
    postgres: &integrations::config::Postgres,
    ask: features::integrations::DatabaseAsk<'_>,
) -> Result<features::integrations::DatabaseAnswer, features::integrations::Unread> {
    let address = private_address(postgres).await?;
    let secret = password(std::path::Path::new(postgres.password_file())).await?;
    let mut config = tokio_postgres::Config::new();
    config
        .host(postgres.host())
        .hostaddr(address)
        .port(postgres.port())
        .dbname(postgres.database())
        .user(postgres.user())
        .password(secret.as_bytes())
        .application_name("garimpo-integrations")
        .ssl_mode(tokio_postgres::config::SslMode::Disable)
        .connect_timeout(CONNECT_MAX);
    let (client, connection) = connect(&config).await.map_err(|error| unread(&error))?;
    let connection = std::pin::pin!(connection);
    tokio::select! {
        answer = answer(&client, postgres, ask) => answer,
        ended = connection => Err(match ended {
            Ok(()) => super::failed("the database closed the connection"),
            Err(error) => unread(&error),
        }),
    }
}

async fn answer(
    client: &tokio_postgres::Client,
    postgres: &integrations::config::Postgres,
    ask: features::integrations::DatabaseAsk<'_>,
) -> Result<features::integrations::DatabaseAnswer, features::integrations::Unread> {
    let begin = format!(
        "BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;
         SET LOCAL statement_timeout = '{}s';
         SET LOCAL lock_timeout = '1s';
         SET LOCAL max_parallel_workers_per_gather = 0;
         SET LOCAL TimeZone = 'UTC';
         SET LOCAL DateStyle = 'ISO';",
        postgres.budget().seconds
    );
    client.batch_execute(&begin).await.map_err(|error| unread(&error))?;
    checked(client, postgres, ask).await
}

pub(super) async fn checked(
    client: &tokio_postgres::Client,
    postgres: &integrations::config::Postgres,
    ask: features::integrations::DatabaseAsk<'_>,
) -> Result<features::integrations::DatabaseAnswer, features::integrations::Unread> {
    let readable = check_role(client, postgres).await?;
    run(client, postgres, &readable, ask).await
}

fn named(items: &[String]) -> String {
    let more = items.len().saturating_sub(NAMED_MAX);
    let shown: Vec<&str> = items.iter().take(NAMED_MAX).map(String::as_str).collect();
    let rest = if more == 0 { String::new() } else { format!(" and {more} more") };
    format!("{}{rest}", shown.join(", "))
}

async fn check_role(
    client: &tokio_postgres::Client,
    postgres: &integrations::config::Postgres,
) -> Result<ReadableColumns, features::integrations::Unread> {
    let functions = postgres.functions();
    let excess: Vec<String> = client
        .query(EXCESS_SQL, &[&functions])
        .await
        .map_err(|error| unread(&error))?
        .iter()
        .map(|row| row.get(0))
        .collect();
    if !excess.is_empty() {
        return Err(super::refused(format!(
            "the role {} may do more than read, so garimpo won't use it: it {}",
            postgres.user(),
            named(&excess)
        )));
    }
    let rows = client.query(READABLE_SQL, &[]).await.map_err(|error| unread(&error))?;
    if rows.len() > READABLE_COLUMNS_MAX {
        return Err(super::refused("the role can read more columns than garimpo checks"));
    }
    let mut readable = ReadableColumns::new();
    let mut unlisted = Vec::new();
    for row in rows {
        let found = Readable { schema: row.get(2), table: row.get(3), column: row.get(4) };
        if !postgres.may_read(&found.schema, &found.table, &found.column) {
            unlisted.push(format!("{}.{}.{}", found.schema, found.table, found.column));
        }
        readable.insert((row.get(0), row.get(1)), found);
    }
    if !unlisted.is_empty() {
        unlisted.sort();
        return Err(super::refused(format!(
            "the role {} can read columns that the project's file doesn't list, so garimpo won't \
             use it: {}",
            postgres.user(),
            named(&unlisted)
        )));
    }
    Ok(readable)
}

const fn kind(found: &tokio_postgres::types::Type) -> integrations::answer::Kind {
    match *found {
        tokio_postgres::types::Type::INT2
        | tokio_postgres::types::Type::INT4
        | tokio_postgres::types::Type::INT8
        | tokio_postgres::types::Type::FLOAT4
        | tokio_postgres::types::Type::FLOAT8
        | tokio_postgres::types::Type::NUMERIC => integrations::answer::Kind::Number,
        tokio_postgres::types::Type::BOOL => integrations::answer::Kind::Boolean,
        tokio_postgres::types::Type::DATE
        | tokio_postgres::types::Type::TIME
        | tokio_postgres::types::Type::TIMETZ
        | tokio_postgres::types::Type::TIMESTAMP
        | tokio_postgres::types::Type::TIMESTAMPTZ
        | tokio_postgres::types::Type::INTERVAL => integrations::answer::Kind::Time,
        _ => integrations::answer::Kind::Other,
    }
}

fn origin<'a>(
    readable: &'a ReadableColumns,
    column: &tokio_postgres::Column,
) -> integrations::answer::Origin<'a> {
    let Some(table) = column.table_oid().filter(|oid| *oid != 0) else {
        return integrations::answer::Origin::Computed;
    };
    let found = column.column_id().and_then(|number| readable.get(&(table, number)));
    let system = ("pg_catalog", "", "");
    let (schema, table, column) = found.map_or(system, |found| {
        (found.schema.as_str(), found.table.as_str(), found.column.as_str())
    });
    integrations::answer::Origin::Column { schema, table, column }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn outputs(
    postgres: &integrations::config::Postgres,
    readable: &ReadableColumns,
    reviewed: &[String],
    statement: &tokio_postgres::Statement,
) -> Result<Vec<(String, integrations::answer::Showing)>, features::integrations::Unread> {
    let columns = statement.columns();
    let columns_max = integrations::answer::COLUMNS_MAX;
    if columns.is_empty() || columns.len() > columns_max {
        return Err(super::refused(format!("a query must return 1..={columns_max} columns")));
    }
    let mut names = std::collections::BTreeSet::new();
    let mut outputs = Vec::with_capacity(columns.len());
    for column in columns {
        let name = column.name();
        if !names.insert(name) {
            return Err(super::refused(format!("two columns are named {name:?}: name each once")));
        }
        let showing = integrations::answer::showing(
            postgres,
            reviewed,
            name,
            kind(column.type_()),
            origin(readable, column),
        );
        outputs.push((name.to_owned(), showing));
    }
    Ok(outputs)
}

fn bounded_sql(
    sql: &str,
    outputs: &[(String, integrations::answer::Showing)],
    rows_max: u32,
) -> String {
    let columns: Vec<String> = outputs
        .iter()
        .map(|(name, showing)| {
            let column = format!("q.{}", quoted(name));
            match showing {
                integrations::answer::Showing::Shown => {
                    format!("pg_catalog.left(({column})::pg_catalog.text, {RAW_CELL_CHARS_MAX})")
                },
                integrations::answer::Showing::Masked => {
                    let masked = integrations::answer::MASKED;
                    format!("CASE WHEN {column} IS NOT NULL THEN '{masked}'::pg_catalog.text END")
                },
            }
        })
        .collect();
    let limit = rows_max + 1;
    format!("SELECT {} FROM (\n{sql}\n) AS q LIMIT {limit}", columns.join(", "))
}

fn planned_cost(messages: &[tokio_postgres::SimpleQueryMessage]) -> Option<f64> {
    let text: String = messages
        .iter()
        .filter_map(|message| match message {
            tokio_postgres::SimpleQueryMessage::Row(row) => row.get(0),
            _ => None,
        })
        .collect();
    let plan: serde_json::Value = serde_json::from_str(&text).ok()?;
    plan.pointer("/0/Plan/Total Cost")?.as_f64().filter(|cost| cost.is_finite())
}

async fn rows(
    client: &tokio_postgres::Client,
    sql: &str,
    columns: usize,
) -> Result<(Vec<Vec<Option<String>>>, bool), features::integrations::Unread> {
    let no_parameters: [&str; 0] = [];
    let stream = client.query_raw(sql, no_parameters).await.map_err(|error| unread(&error))?;
    let mut stream = std::pin::pin!(stream);
    let mut found = Vec::new();
    let mut bytes = 0;
    while let Some(row) = std::future::poll_fn(|context| stream.as_mut().poll_next(context)).await {
        let row = row.map_err(|error| unread(&error))?;
        let cells: Vec<Option<String>> = (0..columns).map(|index| row.get(index)).collect();
        bytes += cells.iter().flatten().map(String::len).sum::<usize>();
        if bytes > RAW_BYTES_MAX {
            return Ok((found, true));
        }
        found.push(cells);
    }
    Ok((found, false))
}

async fn run(
    client: &tokio_postgres::Client,
    postgres: &integrations::config::Postgres,
    readable: &ReadableColumns,
    ask: features::integrations::DatabaseAsk<'_>,
) -> Result<features::integrations::DatabaseAnswer, features::integrations::Unread> {
    let sql = ask.sql.trim_end();
    let sql = sql.strip_suffix(';').unwrap_or(sql);
    let statement = client.prepare(sql).await.map_err(|error| unparsed(&error))?;
    if !statement.params().is_empty() {
        return Err(super::refused("the query has parameters like $1: write the values in it"));
    }
    let outputs = outputs(postgres, readable, ask.shown, &statement)?;
    let budget = postgres.budget();
    let bounded = bounded_sql(sql, &outputs, budget.rows);
    drop(client.prepare(&bounded).await.map_err(|error| unparsed(&error))?);
    let plan = client
        .simple_query(&format!("EXPLAIN (FORMAT JSON) {bounded}"))
        .await
        .map_err(|error| unplanned(&error))?;
    let cost = planned_cost(&plan)
        .ok_or_else(|| super::failed("Postgres gave no cost for the query's plan"))?;
    if cost > f64::from(budget.cost) {
        return Err(super::refused(format!(
            "the planner estimates a cost of {cost:.0}, over the budget of {}: read less",
            budget.cost
        )));
    }
    let (found, cut) = rows(client, &bounded, outputs.len()).await?;
    let rows_max = usize::try_from(budget.rows)
        .unwrap_or_else(|_| unreachable!("a budget has at most 500 rows"));
    let mut rows = integrations::answer::shape(outputs, found, rows_max);
    rows.cut |= cut;
    Ok(features::integrations::DatabaseAnswer { rows, cost })
}
