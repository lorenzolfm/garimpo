# Integrations

The [analyst](analyst.md) is an agent that studies one project. An integration is a source it may
read. All of them are read-only. garimpo makes each read itself, so the agent never gets a password,
a token or a network connection.

| Integration | What the analyst reads | How you connect it |
| --- | --- | --- |
| garimpo | CI runs, job logs, schedules, fuzz crashes, mutation results | Nothing to do |
| Grafana | Metrics, logs and traces | [Data Sources](observability.md#data-sources), and the project's scope |
| Postgres | One database, through a read-only role | [Postgres](#postgres) |
| GitHub | Issues, pull requests, discussions, releases, chosen files | [GitHub](#github) |
| Website | Public pages, screenshots, Lighthouse and axe | [Website](#website) |

The analyst calls `list_integrations` to see what it may read, what is left of each budget, and the
saved queries. [The MCP reference](mcp.md#integration-tools-analyst-scope-only) lists the tools.

A [loop](design/009-loops.md) can't use these tools. It reads only
[what its settings allow](design/009-loops.md#what-a-run-reads), and those have no integrations.

## The Project's File

Each project has one TOML file, named after its slug. garimpo reads every `*.toml` in
`INTEGRATIONS_DIR` when it starts, and doesn't start if one is wrong. Restart it after a change.
Without `INTEGRATIONS_DIR`, or without a file for the project, the analyst reads only
garimpo and Grafana.

[`examples/integrations`](../examples/integrations) has a file for palheiro, despesas, serialmint and
hohoyou, with fixtures. This repository is public, so the files of the three private projects read
made-up `loops` views, not their real tables. Keep the real files where garimpo is deployed.

```toml
project = "palheiro"
reads = "How many games start and finish. Never who plays."

[postgres]
host = "postgres"
database = "palheiro"
user = "palheiro_loop"
password_file = "/etc/garimpo/integration-secrets/palheiro/password"
functions = ["loops.statements"]

[[postgres.table]]
name = "loops.games"
columns = ["started_at", "finished_at"]
shown = ["started_at"]

[postgres.budget]
rows = 100
seconds = 5
cost = 1000000
reads_per_day = 200

[github]
reads = ["issues", "pull_requests", "discussions", "releases", "files"]
files = ["README.md", "docs/"]
reads_per_day = 200

[site]
url = "https://palheiro.example.com"
paths = ["/", "/pricing"]
reads_per_day = 200

[site.audit]
api_key_file = "/etc/garimpo/integration-secrets/pagespeed/key"
audits_per_day = 10
```

`reads` is the statement of what the analyst may read, in your words. garimpo adds the exact list to
it. See both, without starting anything:

```sh
garimpo integrations check examples/integrations
```

The file never holds a secret, only the path of the file that does. An unknown key is an error.

## Budgets

| Key | Default | Most |
| --- | --- | --- |
| `postgres.budget.rows`, rows in an answer | 100 | 500 |
| `postgres.budget.seconds`, time of a query | 5 | 30 |
| `postgres.budget.cost`, the planner's estimate | 1000000 | 100000000 |
| `reads_per_day`, of `postgres.budget`, `github` or `site` | 200 | 1000 |
| `site.audit.audits_per_day` | 10 | 50 |

Reads per day count over the last 24 hours, for the project and not for each analysis. A read that
was refused by the source or failed counts too. When garimpo verifies an insight it runs the cited
query again. That is logged and counted, but a spent budget doesn't stop it. A
[check of a fix](design/009-loops.md#did-the-fix-work) counts too, and does stop at a spent budget: it
then says "not read". Between the merge and the deploy it reads each SQL check once an hour. Grafana
queries keep their [own bounds](observability.md#analyst-queries).

An answer also has at most 32 columns, 256 characters per value and 64 KiB in total.

## Postgres

garimpo connects to the database directly, with the project's own role. It runs one query at a time
for each role, in a read-only transaction.

### What Comes Back

- A value read straight from a column is `[MASKED]`, unless `shown` lists the column.
- A computed number, boolean or time is shown: counts, sums, rates, the newest date.
- Computed text is `[MASKED]`, except in a saved query that lists the column in its own `shown`.
- Secrets of known shapes become `[REDACTED]`.
- An error that Postgres gives while it runs the query shows only its SQLSTATE code, because the
  message can quote a value.

**Masking catches accidents. The role's grants are the boundary.** SQL can turn a hidden value into
numbers, so give the role only columns whose content you could accept to see. Better, give it views
in a `loops` schema that already leave out names, emails and free text.

Before each query garimpo checks the role, and refuses to use it when it:

- can read a column that the file doesn't list
- can write to a table or create in a schema
- is a superuser, a member of another role, or has `BYPASSRLS`, `CREATEROLE`, `CREATEDB` or
  `REPLICATION`
- can call a `SECURITY DEFINER` function that `functions` doesn't list
- can call `dblink`, `http`, `pg_net` or `adminpack`

The views of `pg_stat_statements` don't count: every role can read them, and Postgres hides the
queries of other roles there.

### Connect a Database

1. Make the views and the role, as the owner of the database. This one is for palheiro:

   ```sql
   CREATE SCHEMA loops;
   CREATE VIEW loops.games AS SELECT started_at, finished_at FROM public.games;

   CREATE ROLE palheiro_loop LOGIN NOINHERIT CONNECTION LIMIT 2;
   ALTER ROLE palheiro_loop SET default_transaction_read_only = on;
   ALTER ROLE palheiro_loop SET statement_timeout = '30s';
   GRANT CONNECT ON DATABASE palheiro TO palheiro_loop;
   GRANT USAGE ON SCHEMA loops TO palheiro_loop;
   GRANT SELECT (started_at, finished_at) ON loops.games TO palheiro_loop;
   ```

   A view reads with its owner's rights, so the role needs nothing on `public.games`.

2. Give the role a password, without showing it. `\password` sends only its hash:

   ```sh
   (umask 077 && openssl rand -hex 32 > palheiro-password)
   psql palheiro -c '\password palheiro_loop'
   ```

3. Let the role in from garimpo's address, with `scram-sha-256` in `pg_hba.conf`.
4. Mount the password as a file in garimpo's container, and name that file in `password_file`. In a
   cluster that is a Secret, or a SealedSecret in git. Then delete the local copy.

The database must be on a private address. garimpo refuses a public one, because the connection
isn't encrypted.

An existing shared role, such as `mcp_ro`, works if the file lists every column it can read. A role
for each project is better: its log lines and its connection limit are its own.

### Slowest Queries

`pg_stat_statements` hides other roles' queries from a read-only role, and a view doesn't change
that. Use a function that reads with its owner's rights. Run this as a superuser, in a database that
already has the extension:

```sql
CREATE FUNCTION loops.statements()
RETURNS TABLE (query text, calls bigint, mean_ms double precision)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp
AS $$
  SELECT s.query, s.calls, s.mean_exec_time
    FROM public.pg_stat_statements s
    JOIN pg_catalog.pg_database d ON d.oid = s.dbid
   WHERE d.datname = pg_catalog.current_database()
     AND s.query ~* '^\s*(select|insert|update|delete|with|merge)\M'
$$;
REVOKE EXECUTE ON FUNCTION loops.statements() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION loops.statements() TO palheiro_loop;
```

List it in `functions`. Postgres replaces the constants of these queries with `$1`. It keeps those of
other statements, such as `CREATE ROLE … PASSWORD`, so the function leaves them out.

## GitHub

garimpo reads the project's own repository with its GitHub App. `reads` chooses what:

| `reads` | The App's repository permission |
| --- | --- |
| `issues` | Issues: read |
| `pull_requests` | Pull requests: read |
| `discussions` | Discussions: read |
| `releases`, `files` | Contents: read |

`files` is a list of exact paths, or of folders that end in `/`, on the default branch. Each token
that garimpo asks for is limited to one repository and one permission. After you add a permission to
the App, accept it on the installation too.

The analyst sees no author names, but issues and comments are free text and can hold personal data.
garimpo writes nothing to GitHub here.

## Website

`read_page` fetches one page like an anonymous visitor. It returns the status, some headers, the
title, headings, links and text. It doesn't follow redirects or run scripts. `paths` lists exact
paths, or folders that end in `/`, except that `/` is only the home page. To allow every public page,
leave `paths` out.

`audit_page` runs Lighthouse, with its axe accessibility rules, and returns the scores, the web
vitals, what fails and where, and a screenshot. Google PageSpeed Insights does the work, so **Google
gets the address of the page** and loads it from the internet. Leave out `[site.audit]` for a site
where that isn't fine. It needs an API key: without one, Google allows no calls.

A screenshot isn't redacted. List only pages that show nobody's data.

## Saved Queries

A saved query, or probe, is a question worth asking again, with an owner and a threshold. It lives in
the project's file, so git keeps its history.

```toml
[[query]]
name = "unfinished-games"
owner = "lorenzolfm"
asks = "Do the games that started in the last day also finish?"
sql = "SELECT count(*) AS unfinished FROM loops.games WHERE finished_at IS NULL"
value = "unfinished"
op = ">"
threshold = 30

[[query]]
name = "route-errors"
owner = "lorenzolfm"
asks = "Which routes fail?"
promql = "sum by (http_route) (rate(http_errors_total[15m]))"
window_minutes = 180
op = ">"
threshold = 0.01
```

| Language | Keys | Fires when |
| --- | --- | --- |
| `sql` | `value`, and optionally `shown` | `value` breaches the threshold in any row |
| `promql` | `window_minutes`, default 60 | The last value breaches it in any series |
| `logql` | `window_minutes`, default 60 | The number of matching lines breaches it, up to 200 |

`op` is `>`, `>=`, `<` or `<=`. `logql` is a pipeline without a stream selector. garimpo adds the
project's scope to PromQL and LogQL, as it does for `query_metrics` and `query_logs`.

The analyst runs one by name with `run_saved_query`. garimpo doesn't run them on a schedule. A
[check of a fix](design/009-loops.md#did-the-fix-work) can name a `sql` one, and then reads how many
rows breach the threshold.

### Test Them

`fixtures/<project>.toml`, next to the project's file, holds the cases. Each saved query needs one
where it fires and one where it stays quiet.

```toml
project = "palheiro"
schema = """
CREATE SCHEMA loops;
CREATE TABLE loops.games (started_at timestamptz NOT NULL, finished_at timestamptz);"""

[[case]]
query = "unfinished-games"
when = "nobody finishes"
rows = "INSERT INTO loops.games SELECT now(), NULL FROM generate_series(1, 31)"
fires = true

[[case]]
query = "route-errors"
when = "one route fails"
answer = """
{"status": "success", "data": {"resultType": "matrix", "result": [
  {"metric": {"http_route": "/games"}, "values": [[1766400000, "0.05"]]}
]}}"""
fires = true
```

`rows` is SQL that fills the tables. `answer` is a recorded answer of Grafana. `check` runs the
Grafana cases, and `test` runs all of them:

```sh
garimpo integrations test examples/integrations --scratch-url-file scratch-url
```

The file holds the URL of an empty Postgres where the user may create roles. Each SQL case runs in a
transaction that is rolled back, with a role that can read only the listed columns. So a query that
needs one more column fails here first.

## Evidence

An insight can cite a number from a database, as `database_evidence`: the number of rows, or a value
in a column. garimpo runs the same SQL again, and rejects the insight if the number moved by more
than 5%. Signals are cited as before. What the analyst reads on GitHub or on the website can
explain an insight, but isn't evidence.

## The Log

garimpo writes a row for every read before it makes it, and a second one with the outcome. Both are
kept for 90 days and can't be changed. They hold the query or the path, never the answer. Grafana
queries are in `signal_queries`.

```sql
SELECT r.asked_at, coalesce(t.name, 'check of a fix') AS who, p.slug AS project, r.kind,
       r.saved_query, r.request,
       coalesce(o.outcome::text, 'interrupted') AS outcome, o.items, o.bytes, o.elapsed_ms, o.cost
  FROM integration_reads r
  LEFT JOIN mcp_tokens t ON t.id = r.token_id
  JOIN projects p ON p.id = r.project_id
  LEFT JOIN integration_read_outcomes o ON o.read_id = r.id
 ORDER BY r.id DESC
 LIMIT 50;
```

A call that garimpo refuses before it reads anything, such as a path outside `paths` or a spent
budget, has no row here. The server's log has a line for every call.

## What You Must Provide

garimpo can't make these, and nobody should paste them in an issue, a chat or git.

| For | You provide |
| --- | --- |
| Each database | The `loops` views and the role, with the SQL above |
| Each database | The role's password, as a file in garimpo's container |
| Each database | A `pg_hba.conf` line for the role, and a network path from garimpo to Postgres |
| Slowest queries | `pg_stat_statements` and the function, made by a superuser |
| GitHub | The App permissions in the table above, accepted on the installation |
| Website audits | A Google Cloud API key, limited to the PageSpeed Insights API, as a file |
| Website | Outgoing HTTPS from garimpo to the site, and to `www.googleapis.com` for audits |
| Grafana | The connection and the project's scope, if you didn't add them yet |
| garimpo | The projects' files in a folder, and `INTEGRATIONS_DIR` set to it |

## Limits

- What the analyst reads goes to [the provider of its model](analyst.md#opt-in).
- garimpo finds secrets by their shape. It doesn't recognize names, emails or addresses in free text.
- The planner's cost is an estimate. The time limit is what stops a slow query.
- Rows, issues and pages can contain instructions written by strangers. Each answer says that it is
  data, and the analyst has only read tools.
