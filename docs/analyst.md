# Analyst Runner

garimpo can ask an agent what is worth watching in a project, and why something broke. The agent runs
on your own subscription, in a separate program, `garimpo-analyst`. garimpo queues the work, gives the
agent a read-only token for one project, and checks the answer before it stores it.

The analyst gives garimpo no AI credential: it sends only the answer, the model's name, the token
counts and the cost that the harness reports. The runner never reads, copies or sends the harness's login files.

Nothing installs or starts the runner for you.

## Analyses

| Kind | Asks for |
| --- | --- |
| `observe` | Probes for the project |
| `investigate` | An explanation of one finding, or a review of the project |
| `suggest` | Changes that serve the objective of a [loop](design/009-loops.md), with options. For a loop with a page to redesign, designs of it |
| `revise` | A new version of one [design](design/010-design-canvas.md), from a person's comments |

An analysis is queued by:

- **Propose probes** or **Review project**, on the project's Observability page.
- A new finding of the project, less than 24 hours old. The most severe ones go first.
- Each new day (UTC), as one review.
- **Run now** on a loop, or the loop's cadence.
- **Ask for a revision**, on the canvas of a design.

The `enqueue-analyses` cron queues what no person asked for. It runs every 5 minutes.

### Opt-In

Analysis is off for every project until you turn it on, on the project's Observability page. The
project needs an enabled scope first. Turning it off cancels the open analyses and revokes their
tokens. A disabled project is never analyzed.

Loops are apart from this switch. Creating a loop is its opt-in, it needs no enabled scope unless it
reads signals, and pausing it cancels its open run and revokes the token.

**What the agent reads goes to the harness's provider.** That includes job logs, log lines, span
attributes, and what the project's [integrations](integrations.md) allow. garimpo masks secrets of
known shapes first. This catches accidents and isn't a boundary:
a secret of an unknown shape passes.

### Budgets

| Budget | Limit |
| --- | --- |
| All projects, per day | 20 |
| One project, per day | 5 |
| One finding, per 7 days | 2 |

Days are UTC. The page shows the two daily budgets and says when one is reached. Runs of loops count
in both, and each loop also has its own weekly budget of runs and tokens. A revision of a design
counts in all of them but the project's.

### Leases

A runner leases one analysis at a time, for 60 seconds, and renews every 20. A run has 20 minutes and
40 turns. An analysis is tried at most 3 times. When the lease runs out, or the runner stops on
SIGTERM, the analysis returns to the queue.

Each attempt gets its own `analyst` [MCP token](mcp.md#analyst-tokens), bound to the project. It
expires one minute after the run's deadline. For a loop, garimpo also refuses the tools outside what
the loop may read. garimpo revokes it as soon as the attempt ends, so an old
attempt can't keep reading.

One tool call can take up to 3 minutes. The runner sets that limit because Claude Code drops a call
to a remote server after one minute, and [a website audit](integrations.md) can take two.

## Verification

The agent returns JSON that matches a schema. garimpo then checks each item, and lists what it
rejected with the reason.

An insight must cite results that this analysis read with its own token. garimpo runs each cited query
again, through the same scope, and rejects the insight when:

- it cites nothing, or a result from elsewhere
- a cited value is more than 5% away from what the query returns now
- an earlier insight has the same title or cites the same evidence, unless its outcome was measured. A
  dismissed one counts too
- the project already has 100 open insights

An explanation of a finding also has one to three [solutions](design/007-sentinel.md#solutions) when its
evidence shows a cause. garimpo drops them all when no insight survives, or when one of them cites a
result that no surviving insight cites. The explanation and the solutions show on the finding's page,
and the explanation and the recommended solution go into the text of its waiting suggestion. Nothing is
filed until a person presses **Start**. See [Sentinel](design/007-sentinel.md#investigations).

A proposed probe must run inside the project's scope and return data. It is rejected when it would have
fired at more than half of the points of the last 7 days, when it repeats a probe, or when 32 proposals
are already waiting.

A suggestion must have two or three options and cite a signal, a CI run of the project or a page that
the run visited. See [what is checked](design/009-loops.md#what-is-checked).

Proposed probes and insights wait for a person. See [Review](#review).

## Review

The project's Observability page lists the proposed probes and the insights. A proposed probe doesn't
run, and no issue is filed, until a signed-in person presses the button.

### Proposed Probes

Each one shows what it watches and why, its query, and the last 7 days of data with the threshold on
the chart and how often it would have fired. A link opens the same query in Grafana.

- Edit the query, threshold or window, and **Try on the last 7 days** to see the week again. garimpo
  keeps an edited query inside the project's scope, both when you try it and when you accept it.
- **Accept** makes it a [project probe](observability.md#data-sources), which the next sweep runs.
- **Reject** asks why. Later `observe` runs get the last 40 rejected probes with their reasons.

### Insights

An insight says what is happening, why it matters, how confident the agent is, and two or three ways
to deal with it, with one recommended. It charts each cited query, links it to Grafana, and names the
harness and the model that wrote it. The most severe and most confident ones come first.

**Dismiss** asks why: wrong, already known, or not worth it. The next analyses get the title, the reason
and your note. Insights that share a query with one that was wrong or not worth it rank lower.

**File this issue** shows the exact text first, and you can edit it. garimpo never files one alone. The
issue gets the label `garimpo-insight` and a link back. The text leaves out:

| What | When |
| --- | --- |
| Log lines that the agent copied | Always |
| Log queries, as they can quote a line | Always |
| Personal details of known shapes | In a public repository |
| The cited queries of the project's database, with their numbers | In a public repository |

To find copied log lines, garimpo reads again the logs and the CI job logs that the analysis read, and
replaces each run of 5 or more of their words with `[log line left out]`. A shorter line counts from
3 words. It does that before it stores the insight. When it can't read the logs again, the analysis goes
back to the queue. An agent can still describe a line in other words, or write a number that it read in
the database, so read the text before you file it.

### Did It Help?

An agent can name one of the cited queries as the one that shows whether the work paid off. When the
issue closes, garimpo waits for that query's window and one more hour, and runs it again. It says
whether the value improved, got worse or didn't change, with 10% as the least change that counts, and
shows both charts. It measures again every 7 days, for 28 days. Later analyses get the outcome.

The `reflect-insights` cron does this every 5 minutes, together with the [CI insights](ci-insights.md).

## Run It

Build it with `nix build .#garimpo-analyst`. Choose a harness:

- `claude` (default when no API provider is configured): uses a local `claude` CLI logged in to an
  Anthropic subscription.
- `anthropic`: calls the Anthropic Messages API (`/v1/messages`) in-process using an API key file.
- `openai`: calls the OpenAI Chat Completions API (`/v1/chat/completions`) in-process using an API
  key file (also works with OpenAI-compatible endpoints via `MODEL_API_URL`).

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
   starts don't need `--token-file`. Give each runner its own `--state-dir`: a second runner on the
   same one exits with an error.

With `--token-file` and no credential yet, the runner doesn't exit. It looks at the file every 5
seconds, and logs what it waits for: the file, a token in it, a new token after garimpo refused one,
or garimpo itself. `garimpo-analyst save-token --token-file <file>` writes the token on its stdin to
that file, with mode 0600.

`--server` is plain `http://`, so reach it inside the cluster or over the tailnet. For the `claude`
harness, choose the model with `--claude-model`, and the binary with `--claude-binary`.

### Shared Provider Configuration (Sentinel and Analyst)

`garimpo-analyst` reads the same environment variables as Sentinel so one deployment configuration
can drive both services. Switching between `anthropic`, `openai`, and `claude` requires only a
configuration change and a restart.

| Environment variable | CLI flag | Description |
| --- | --- | --- |
| `MODEL_PROVIDER` | `--model-provider` | `claude`, `anthropic`, or `openai`. Defaults to `anthropic` when `MODEL_API_KEY_FILE` is set, or `claude` otherwise. |
| `MODEL_NAME` | `--model-name` | Model name for `anthropic` or `openai` (for example `claude-sonnet-4-20250514` or `gpt-4.1`). Required for API providers. |
| `MODEL_API_URL` | `--model-api-url` | Optional base URL (defaults to `https://api.anthropic.com` or `https://api.openai.com`). |
| `MODEL_API_KEY_FILE` | `--model-api-key-file` | Absolute path to a file holding the provider API key. Required for API providers. |

CLI flags override environment variables.

Example with OpenAI:

```sh
MODEL_PROVIDER=openai \
MODEL_NAME=gpt-4.1 \
MODEL_API_KEY_FILE=/run/secrets/openai-api-key \
garimpo-analyst run \
  --server http://garimpo:50051 \
  --mcp-url https://garimpo.example/mcp \
  --state-dir "$HOME/.local/state/garimpo-analyst"
```

Example with Anthropic or a custom endpoint:

```sh
MODEL_PROVIDER=anthropic \
MODEL_NAME=claude-sonnet-4-20250514 \
MODEL_API_URL=https://api.anthropic.com \
MODEL_API_KEY_FILE=/run/secrets/anthropic-api-key \
garimpo-analyst run \
  --server http://garimpo:50051 \
  --mcp-url https://garimpo.example/mcp \
  --state-dir "$HOME/.local/state/garimpo-analyst"
```

### Pages Need a Browser

A loop with pages needs a runner that can open them. Name a Chrome or Chromium:

```sh
garimpo-analyst run … --browser-binary google-chrome
```

The runner starts it once to check it, and exits with an error when it doesn't answer. Without the
option, the runner never gets such a loop, and it waits in the queue for a runner that has it.

For more accessibility checks on [the pages of a tour](design/011-loop-templates.md#pages), give it
axe-core. garimpo doesn't ship it, because it has its own license, MPL-2.0:

```sh
axe="$(nix build --no-link --print-out-paths github:lorenzolfm/garimpo#axe-core)"
garimpo-analyst run … --browser-binary google-chrome --axe-script "$axe/axe.min.js"
```

The runner drives the browser, and the agent never does: it only sees the screenshots. Each capture
starts the browser headless, with a new profile that is deleted after it and a `HOME` of its own, so
it has none of your cookies, logins or extensions. The two talk over pipes, so no debugging port is
open. The browser keeps its own sandbox.

It opens only public `https://` addresses. All it asks for goes through a proxy inside the runner,
which looks each name up, refuses it if any of its addresses is private, and connects to the address
that it checked. So a page, a redirect or a script can't reach your machine, your LAN, your tailnet
or a cloud's metadata. This also means:

- A staging site on a private address, such as a tailnet name, can't be opened.
- A redirect through plain `http://` fails, even when it ends at an `https://` page.
- A host of yours with a public address isn't protected, even if only your network can reach it.

The log names the first private addresses that each visit was refused.

`garimpo admin analyst list` shows the runners. `garimpo admin analyst revoke --name desktop` cuts one
off.

## Run It in a Cluster

CI publishes the private image `ghcr.io/lorenzolfm/garimpo-analyst` from `main`. It holds
`garimpo-analyst`, a `claude` pinned by `flake.lock`, and CA certificates. It has no shell and no
login. Build it with `nix build .#analystImage`.

For API providers (`anthropic` or `openai`), build the API-only image with
`nix build .#analystApiImage`. It bundles only `garimpo-analyst` and CA certificates, omitting the
unfree `claude-code` package. Pass `MODEL_PROVIDER`, `MODEL_NAME`, optional `MODEL_API_URL`, and a
mounted `MODEL_API_KEY_FILE` secret to the container.

The image has no browser, so it takes no designs and no loops with pages. A browser that opens web pages doesn't belong
in the pod that holds the Claude login, where its own sandbox can't start either. Run a second
runner with `--browser-binary` on a workstation for them.

Run one replica, replaced with `Recreate`, so that two runners never share a login. Keep it out of the
garimpo server's pod, which holds the database password and the keys.

The image runs as `65532:65532`, and works with a read-only root filesystem and no capabilities. It
needs two volumes:

| Mount | Holds |
| --- | --- |
| `/var/lib/garimpo-analyst` | `HOME`, with the Claude login, and the state directory. Persistent |
| `/tmp` | Temporary files of `claude`. An `emptyDir` is enough |

User 65532 must own the first volume, with mode 0700. If you use `fsGroup`, set
`fsGroupChangePolicy: OnRootMismatch`, or each start makes the login readable by the group.

An option and its value are separate arguments:

```yaml
args:
  - run
  - --server
  - http://garimpo:50051
  - --mcp-url
  - http://garimpo:8082/mcp
  - --state-dir
  - /var/lib/garimpo-analyst/state
  - --token-file
  - /var/lib/garimpo-analyst/pairing-token
```

### Addresses

| To | For |
| --- | --- |
| Cluster DNS | Names |
| garimpo's gRPC port, 50051 | Pairing, leases and answers |
| garimpo's MCP port, 8082 | What the agent reads |
| The internet on 443 | Claude's login and API |

Nothing connects to the runner. garimpo's `MCP_SOCKET` must listen on the pod's address, as
`0.0.0.0:8082`: on `127.0.0.1` the runner pairs, but the agent can't read anything.

### Set It Up

The pod stays up without a token or a login, so do both inside it.

1. Pair it. This doesn't print the token:

   ```sh
   kubectl exec deploy/garimpo -c garimpo -- /proc/1/exe admin analyst create --name homelab \
     | sed -n 's/^pairing token: //p' \
     | kubectl exec -i deploy/garimpo-analyst -- garimpo-analyst save-token \
         --token-file /var/lib/garimpo-analyst/pairing-token
   ```

2. Log in. Open the URL it prints, and paste the code back:

   ```sh
   kubectl exec -it deploy/garimpo-analyst -- claude auth login
   ```

   The login is on the volume, so it survives a restart. A runner that found no login looks again
   after 15 minutes. Restart the pod to make it look now.

Anyone who can exec into the pod, or read its volume, can use the subscription.

### Cut It Off

1. Log out while the pod still runs: `kubectl exec deploy/garimpo-analyst -- claude auth logout`.
2. Revoke its garimpo credential. The runner then exits with an error at each start, so scale it to
   zero.

   ```sh
   kubectl exec deploy/garimpo -c garimpo -- /proc/1/exe admin analyst revoke --name homelab
   ```

3. Delete the volume. A new one needs a new token and a new login.

## Harnesses

### `claude`

Each run starts `claude -p` in a new, empty folder with mode 0700 and a random name, under
`<state-dir>/work`. The runner removes it after the run, and clears `<state-dir>/work` at each start.
The environment is cleared too. Only `HOME`,
`PATH`, `USER`, `LOGNAME`, `LANG`, `LC_ALL`, `TMPDIR`, `CLAUDE_CONFIG_DIR`, `SSL_CERT_FILE` and
`NIX_SSL_CERT_FILE` pass through, so `ANTHROPIC_API_KEY` never does.

| Flags | Guarantee |
| --- | --- |
| `--tools ""` | No shell, file or web tool |
| `--strict-mcp-config`, `--mcp-config` | garimpo is the only MCP server |
| `--allowedTools` | Only garimpo's read, signal and integration tools |
| `--permission-mode dontAsk`, `--permission-prompts none` | Anything else is refused |
| `--setting-sources ""`, `--restricted`, `--disable-slash-commands` | No settings, hooks or skills |
| `--no-session-persistence` | The run isn't saved as a session |
| `--json-schema`, `--output-format json`, `--verbose` | A checked answer, and the limit's reset time |
| `--input-format stream-json`, `--output-format stream-json` | For designs and pages: the screenshots go in on stdin, beside the prompt |
| `--max-turns` | A bound on the run |

Before each run, the runner asks `claude auth status --json`. It goes on only with a subscription login
to Anthropic, and no API key as the source. `--bare` is never used, as it turns
subscription login off.

The harness pauses, and the analysis returns to the queue without using up an attempt, when:

- the subscription's limit is reached: until its reset time
- a run was billed as extra usage: until the reset time, after that run
- `claude` is missing, logged out, or logged in with an API key: for 15 minutes, then it looks again
- the provider doesn't answer: for 5 minutes

### `anthropic` and `openai`

The direct HTTP API harness runs in-process inside `garimpo-analyst` with no shell, file, or web
tools and no child processes. It reads the API key once at startup from `MODEL_API_KEY_FILE` into a
zeroizing buffer and never logs it or passes it to subprocesses.

- `anthropic` calls `/v1/messages` with `x-api-key` and `anthropic-version: 2023-06-01`.
- `openai` calls `/v1/chat/completions` with `Authorization: Bearer` and `response_format: { "type": "json_object" }`.
- Both query `tools/list` on garimpo's MCP endpoint and advertise only garimpo's 20 read-only tools.
  Disallowed tool calls are refused without contacting MCP.
- WebP screenshots for design and page loops are forwarded inline as base64 image blocks.
- Each run is bounded by `turns_max`, and the final response must be a valid JSON object matching
  the analysis schema's required fields.

The API harness pauses, and returns the analysis to the queue without using up an attempt, when:

- the provider returns HTTP `429`: for `Retry-After` seconds if given, otherwise 15 minutes
- the provider returns HTTP `401` or `403`: for 15 minutes
- the provider returns HTTP `5xx`: for 5 minutes

### `codex`

Left out. In `codex-cli` 0.179.0, a shell command under `--sandbox read-only` can't reach the network,
but it can read the home folder, and so the login files.
