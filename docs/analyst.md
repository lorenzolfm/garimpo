# Analyst Runner

garimpo can ask an agent what is worth watching in a project, and why something broke. The agent runs
on your own subscription, in a separate program, `garimpo-analyst`. garimpo queues the work, gives the
agent a read-only token for one project, and checks the answer before it stores it.

The analyst gives garimpo no AI credential: it sends only the answer, the model's name and the token
counts. The runner never reads, copies or sends the harness's login files.

Nothing installs or starts the runner for you.

## Analyses

| Kind | Asks for |
| --- | --- |
| `observe` | Probes for the project |
| `investigate` | An explanation of one finding, or a review of the project |

An analysis is queued by:

- **Propose probes** or **Review project**, on the project's Observability page.
- A new finding of the project, less than 24 hours old.
- Each new day (UTC), as one review.

The `enqueue-analyses` cron queues the last two. It runs every 5 minutes.

### Opt-In

Analysis is off for every project until you turn it on, on the project's Observability page. The
project needs an enabled scope first. Turning it off cancels the open analyses and revokes their
tokens. A disabled project is never analyzed.

**What the agent reads goes to the harness's provider.** That includes job logs, log lines and span
attributes. garimpo masks secrets of known shapes first. This catches accidents and isn't a boundary:
a secret of an unknown shape passes.

### Budgets

| Budget | Limit |
| --- | --- |
| All projects, per day | 20 |
| One project, per day | 5 |
| One finding, per 7 days | 2 |

Days are UTC. The page shows the two daily budgets and says when one is reached.

### Leases

A runner leases one analysis at a time, for 60 seconds, and renews every 20. A run has 20 minutes and
40 turns. An analysis is tried at most 3 times. When the lease runs out, or the runner stops on
SIGTERM, the analysis returns to the queue.

Each attempt gets its own `analyst` [MCP token](mcp.md#analyst-tokens), bound to the project. It
expires one minute after the run's deadline. garimpo revokes it as soon as the attempt ends, so an old
attempt can't keep reading.

## Verification

The agent returns JSON that matches a schema. garimpo then checks each item, and lists what it
rejected with the reason.

An insight must cite results that this analysis read with its own token. garimpo runs each cited query
again, through the same scope, and rejects the insight when:

- it cites nothing, or a result from elsewhere
- a cited value is more than 5% away from what the query returns now
- an open insight has the same title
- the project already has 100 open insights

A proposed probe must run inside the project's scope and return data. It is rejected when it would have
fired at more than half of the points of the last 7 days, when it repeats a probe, or when 32 proposals
are already waiting.

Proposed probes are stored and shown, and don't run. Accepting them is
[#375](https://github.com/lorenzolfm/garimpo/issues/375).

## Run It

Build it with `nix build .#garimpo-analyst`. The machine needs `claude`, logged in to a subscription
as the user that runs the analyst.

1. Make a pairing token on the server. It works once, for 15 minutes.

   ```sh
   garimpo admin analyst create --name desktop
   ```

2. Save the token to a file that only that user can read, and start the runner:

   ```sh
   garimpo-analyst run \
     --server http://garimpo:50051 \
     --mcp-url https://garimpo.example/mcp \
     --state-dir "$HOME/.local/state/garimpo-analyst" \
     --token-file "$HOME/.local/state/garimpo-analyst-token"
   ```

   It exchanges the token for a credential, kept in `<state-dir>/credential` with mode 0600. Later
   starts don't need `--token-file`.

`--server` is plain `http://`, so reach it inside the cluster or over the tailnet. Choose the model with
`--claude-model`, and the binary with `--claude-binary`.

`garimpo admin analyst list` shows the runners. `garimpo admin analyst revoke --name desktop` cuts one
off.

## Harnesses

### `claude`

Each run starts `claude -p` in an empty temporary folder, with a cleared environment. Only `HOME`,
`PATH`, `USER`, `LOGNAME`, `LANG`, `LC_ALL`, `TMPDIR`, `CLAUDE_CONFIG_DIR`, `SSL_CERT_FILE` and
`NIX_SSL_CERT_FILE` pass through, so `ANTHROPIC_API_KEY` never does.

| Flags | Guarantee |
| --- | --- |
| `--tools ""` | No shell, file or web tool |
| `--strict-mcp-config`, `--mcp-config` | garimpo is the only MCP server |
| `--allowedTools` | Only garimpo's read and signal tools |
| `--permission-mode dontAsk`, `--permission-prompts none` | Anything else is refused |
| `--setting-sources ""`, `--restricted`, `--disable-slash-commands` | No settings, hooks or skills |
| `--no-session-persistence` | The run isn't saved as a session |
| `--json-schema`, `--output-format json`, `--verbose` | A checked answer, and the limit's reset time |
| `--max-turns` | A bound on the run |

Before each run, the runner asks `claude auth status --json`. It goes on only with a subscription login
to Anthropic, and no API key as the source. `--bare` is never used, as it turns
subscription login off.

The harness pauses, and the analysis returns to the queue without using up an attempt, when:

- the subscription's limit is reached: until its reset time
- a run was billed as extra usage: until the reset time, after that run
- `claude` is missing, logged out, or logged in with an API key: for 15 minutes, then it looks again
- the provider doesn't answer: for 5 minutes

### `codex`

Left out. In `codex-cli` 0.179.0, a shell command under `--sandbox read-only` can't reach the network,
but it can read the home folder, and so the login files.
