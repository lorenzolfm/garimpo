# garimpo

[![Build status](https://garimpo-hooks.lorenzo.sh/badges/garimpo.svg)](https://github.com/lorenzolfm/garimpo/commits/main)

Self-hosted Rust + Nix CI, continuous fuzzing and mutation testing for `lorenzolfm`'s repositories: `garimpo` (server), `garimpo-worker` and `garimpo-web`. This repo was called `ci`; it takes over the earlier standalone `garimpo` project (#29).

## Quick start

To run garimpo yourself, follow [docs/quickstart.md](docs/quickstart.md), or give it to your AI agent.
[llms.txt](llms.txt) points an agent to it and to the reference docs.

## Goals

1. **Order-of-magnitude faster PR CI** (target: 1–3 min per PR instead of 10–90 min) at **$0/month** marginal infra cost.
2. **Homelab-first self-hosted execution** on `homelab-2` with Garimpo's
   [signed binary cache](docs/worker.md#binary-cache-uploads) and Tailscale/VPS networking,
   keeping the `nixos` workstation free during work hours.
3. **Nightly batch jobs on `garimpo`:** Move heavy `libFuzzer` and full `cargo-mutants` sweeps off GitHub Actions into `garimpo`'s nightly scheduler.
4. **Zero DoS / untrusted-code exposure on self-hosted machines:** Never execute fork PRs on self-hosted runners (same-repo PRs, including trusted repo bots, run on `homelab-2` while only `lorenzolfm` writes code here; #203 tracks a multi-contributor trust policy).
5. **Single source of truth for Rust + Nix CI:** Eliminate duplicating workflow fixes across `elo`, `serialmint`, `scaffold`, `lune`, `pg-state-machine`, `wt`, etc.

## Onboarding a Repository

Adding a repository to `garimpo` takes two steps — and configuration always stays in git (`garimpo` never enrolls a repository on its own):

1. **Give the GitHub App access once.** In GitHub (`Settings → Applications → Installed GitHub Apps → garimpo → Configure`), grant repository access to **All repositories** (recommended, so you never repeat this step — `garimpo` still refuses any repository not declared in `projects.toml`) or add the specific repository.
2. **Add one entry in `projects.toml` in git** (`lorenzolfm/homelab` `apps/garimpo/`):

   ```toml
   [[projects]]
   slug = "my-repo"
   repo = "lorenzolfm/my-repo"
   ```

   Both `github_repo_id` and `installation_id` are optional: when omitted, `garimpo` reads them from the GitHub App installation at startup/reload and logs them. Open `/projects` to:

   - see any declared repository the App cannot see (which fails loudly instead of silently),
   - copy the exact ready-to-paste `[[projects]]` block for any repository visible to the App that is not yet declared, and
   - verify per project whether its root flake exposed `checks.x86_64-linux` on the last run.

Garimpo runs CI for trusted pushes to the project's default branch and for non-draft PRs when
they open, reopen, receive a new head commit, or are marked ready for review. After changing a PR's
target branch, push a new commit to get a check against the current target.

A push starts no run when the message of its head commit contains `[skip ci]`, `[ci skip]`,
`[no ci]`, `[skip actions]` or `[actions skip]`, in upper or lower case, or when its last line is
`skip-checks: true`. A skipped push to the default branch still syncs the manifest. PRs ignore these
markers and still get a check. A squash merge can copy the messages of its commits, so a marker in
one of them also skips the run, and any deploy, of the merge.

Trusted tag pushes also start CI by default. To limit tags, enable additional branches, or opt into
CI runs on draft PRs, add a `[triggers]` table to the project's `garimpo.toml` on the default
branch.

```toml
[triggers]
on_push = true
branches = ["release/*"]
on_tag = true
tags = ["v*"]
on_draft_pull_request = true
```

Patterns match the whole name without the Git ref prefix. A `*` matches any sequence, including
slashes. An empty branch list adds no branches. An empty tag list allows all tags. Set
`on_tag = false` to disable tag runs or `on_push = false` to disable additional branch runs. Set
`on_draft_pull_request = true` to run CI on draft PRs (draft PRs are skipped by default).
Default-branch pushes still run CI and sync the manifest. A tag with the same name never syncs it.
In `ci.toml`, use `when.event = ["tag"]` for tag steps and `when.event = ["push"]` for branch
steps. To limit a step to particular tags, use a full ref such as `when.branch = ["refs/tags/v*"]`.

To run CI on a schedule, add up to 16 `[[triggers.schedules]]` entries to `garimpo.toml`:

```toml
[[triggers.schedules]]
name = "weekly-audit"
cron = "0 6 * * 1"
branch = "main"
time_zone = "America/New_York"
```

Only `cron` is required. It takes five fields and must leave at least 5 minutes between runs.
`branch` defaults to the project's default branch and `time_zone` to `UTC`. A local time that a
clock change skips does not run, and one that it repeats runs twice. A `garimpo.toml` with a schedule
needs no `[[fuzz_targets]]` or `[[mutation_targets]]`.

**Upgrade the server and every worker, including the MacBook, before a repository adds a
`garimpo.toml` that has schedules but no targets.** An older server doesn't store its schedules, and
an older worker fails every run of a commit with that file, also on a push or pull request.

The run uses the branch's last commit that garimpo accepted from a push or a same-repository PR.
Until there is one, the schedule is skipped with a warning in the server log, so a branch other
than the default usually needs `on_push = true` and an entry in `triggers.branches`. A minute
missed while the server is down is not made up. Schedules come only from the synced
`garimpo.toml`, not from `config_override_toml`.

`when.event = ["schedule"]` in `ci.toml` runs a step on every schedule. To run a step only on some
of them, give each schedule a `name` and list the names in `when.schedule`:

```toml
[[steps]]
name = "advisories"
command = "cargo deny check advisories"
when.schedule = ["weekly-audit"]
```

`when.schedule` implies `when.event = ["schedule"]`. If you also set `when.event`, it must contain
`"schedule"`, and the names restrict only the scheduled runs. Every run of a commit fails, also on a
push or pull request, if the `garimpo.toml` in that commit has no schedule with that name, or if
`when.branch` excludes the schedule's branch. `garimpo-worker validate-config` finds both mistakes.
A step can read the name of the schedule in `GARIMPO_SCHEDULE`.

**Upgrade every worker, including the MacBook, before using `when.schedule` in a repository.** Older
workers reject unknown keys in `ci.toml`, so every run that they take fails.

The schedule page shows each run of these schedules in its week calendar, above the hours, because
they reserve no machine. A past run links to its CI run, or says that it was missed or why it was
skipped. A schedule that runs more than five times a day gets one entry per day with the counts.

To see what a PR adds to the cost of each run, add a `[machine_minutes]` table to `garimpo.toml` on
the default branch. Both keys are optional, and these are their defaults:

```toml
[machine_minutes]
max_increase = 10
accept_label = "ci-cost-increase"
```

After each PR run that passes, garimpo then posts the check `garimpo / machine minutes`. It says how
many minutes the PR adds, and lists them per job:

| Job | What counts |
| --- | --- |
| New | Its whole time |
| Slower | The difference from the median of the last 10 merged PRs, but only if it took longer and used more CPU than in all of them |
| Removed | The median, as saved time |
| Cache hit, fuzzing, mutation testing | Nothing |

- A job is new if none of those merged PRs had it, not even as skipped by `when.paths`, and the
  default branch didn't build it in the last 30 days.
- The check fails if the PR adds more than `max_increase` minutes. To accept the increase, add the
  label to the PR. The check then passes without a new run, and fails again if you remove the label.
- It compares with merged PRs and not with the runs of the default branch, because those get most
  results from the cache that the PR filled. It needs at least 3 merged PRs with a passed run, and is
  neutral until then.
- It is also neutral when the PR adds a job whose result was already in a cache, for example because
  you built it on a machine that is also a worker. garimpo then doesn't know how long it takes.
- It is not a part of `garimpo / all`. To block a merge on it, make it a required check on GitHub.

**Upgrade the server and every worker, including the MacBook, before adding `[machine_minutes]`.**
Older ones reject unknown keys in `garimpo.toml`.

For manual steps, put a checklist in the pull request description:

```markdown
## Before merge

- [ ] Create the directory on the host
- [x] Add the deploy secret
```

**Upgrade the server to this version first**, then set `before_merge_check = true` in the project's
`[[projects]]` entry in `projects.toml`. It defaults to off. Workers need no upgrade.
The server posts `garimpo / before merge` on open PRs, including drafts and held bot PRs.
It lists unchecked tasks under `Before merge` or `Before merging` and passes when there are none,
even without a section. Editing the description updates the check without starting a run.
If PRs share a head commit, all of their checklists must pass.

The check is separate from `garimpo / all`. Make it a required check on GitHub to block merges.
Anyone who can edit the description can tick a box. Use it as a reminder, never as a security control.

Each step runs once by default. Set `retries` from 0 to 3 for extra attempts after a failure or
timeout. With `retries = 2`, garimpo waits one minute before the second attempt and five minutes
before the third. A fourth attempt also waits five minutes. The worker slot is free during each
wait. Cancelling the run or replacing a queued deploy stops its retries. Each attempt starts with
a numbered line in the job log. For local testing, `garimpo-worker run-local` uses the same
attempt limit and retries immediately.

Only retry steps that are safe to run twice, even after a partial failure. Garimpo's deploy
checks what homelab already pins before changing it. Upgrade every worker, including the MacBook,
before using `retries` or `safe_to_retry` in a repository. Older workers reject unknown keys in
`ci.toml`.

Without any setting, garimpo also retries a job that failed on
[the infrastructure or the network](docs/worker.md#automatic-retries), and never one that failed
on its code. `safe_to_retry` says whether that may run a step again after it started:

```toml
[[steps]]
name = "deploy"
command = "./scripts/deploy.sh"
secrets = ["DEPLOY_TOKEN"]
safe_to_retry = true
```

| Step | Default |
| --- | --- |
| No `secrets` | `true` |
| With `secrets` | `false`, because it may already have changed something |
| `retries` from 1 to 3, or `max_attempts` above 1 | `true` |
| `retries = 0` | `false` |

Set `safe_to_retry = false`, or `retries = 0`, for a step without secrets that must not run twice.
Set `safe_to_retry = true` only when running the step again after it stopped at any point does no
harm. A setting that contradicts `retries` or `max_attempts` is an error.

For immediate retries, `max_attempts` still accepts 1 to 100 including the first attempt.
Choose either `retries` or `max_attempts`. With `allow_failure = true`, an exhausted failure or
timeout stays visible and counts as success for dependencies and the run.

Every job has a time limit. A step gets 30 minutes, and a flake check or another flake output gets
45. A job that reaches its limit is stopped, ends as timed out with the limit and the last lines of
its log in its summary, and fails the run. To change a limit, set 1 to 14400 seconds:

```toml
[nix.timeout_secs]
nixosModuleBoot = 5400
"packages.{system}.image" = 3600

[[steps]]
name = "deploy"
command = "./scripts/deploy.sh"
timeout_secs = 5400
```

A name under `nix.timeout_secs` is the full flake attribute, which wins, or its last part, which
covers the check and the package of that name. An attribute that names its system wins over one
with `{system}`. At most 256 names can have a limit. The log of each evaluation lists the names that
match no job of its system.
Upgrade every worker before using `nix.timeout_secs`, because older workers reject the key.
[Time limits](docs/worker.md#time-limits) has the measurements behind the defaults.

To give a step project secrets, add them on the project's Secrets tab and list their names:

```toml
[[steps]]
name = "deploy"
needs = ["lint", "test"]
command = "./scripts/deploy.sh"
secrets = ["DEPLOY_TOKEN"]
when.event = ["push"]
when.branch = ["main"]
```

The step gets them as environment variables, and no other step does. Garimpo replaces their values
with `[REDACTED]` in the log, summary, annotations and JUnit reports. It doesn't change files in
`artifacts`, so keep secrets out of them.

A run may receive a secret only if it is for a branch or tag that the secret's pattern matches. Pull
request runs never get secrets. If a run may not receive every secret that a step lists, the step
fails before it starts. Otherwise it runs on a worker with the reserved label `deploy`, which runs
only such steps. Until one is free, the step stays queued and the run says that it waits for a
deploy worker. Asking for the label `deploy` in `ci.toml` doesn't get a job onto that worker.
[Steps with secrets](docs/worker.md#steps-with-secrets) explains how to run one.

If a deploy spends most of its time building, let that worker build while the checks run. Add
`env = { GARIMPO_PREPARE = "nix build --no-link .#deploy" }` to the step. The command gets no
secrets, and the step still waits for its needs. See
[how it works](docs/worker.md#prepare-a-deploy-while-the-checks-run).

A step with secrets that runs on a push to the default branch counts as a deploy, and it must need
every other job of that run: the flake checks, the `extra_outputs` and the steps. Otherwise a check
that somebody adds later wouldn't hold back the deploy. If a job must not hold it back, say why:

```toml
[nix.deploy_gate_exempt]
"packages.{system}.fuzzImage" = "Only the fuzz runs use this image."

[[steps]]
name = "benchmark"
command = "./scripts/benchmark.sh"
deploy_gate_exempt = "The results are only advice."
```

The evaluation of each pull request and of each push to the default branch checks this, because only
it knows the flake checks. If a job is missing, the evaluation fails with the names of the deploy and
of the job, no other job of the run starts, and `garimpo / all` fails.

- A deploy also waits for what its needs wait for, except behind a step with `allow_failure` or with
  another `when.status` than `"on_success"`. One step can thus collect more than 64 jobs.
- A step with `when.paths` counts even if no file matches. A deploy that needs it is skipped with it,
  so exempt it or remove `when.paths`.
- A step with `when.status = "on_failure"` is left out, also if it has secrets. A deploy that needs it
  is skipped whenever everything passes.
- A deploy with `when.status = "always"` waits for its needs but also runs after one of them fails, so
  this rule can't protect it.
- Two deploys must also be in order, or one needs a reason. A step that needs the deploy is left out.
- The mutation run of `[mutation_diff]` is left out, because no step can need it.
- A name under `nix.deploy_gate_exempt` matches like one under `nix.timeout_secs`. A reason has up to
  256 bytes. The log of the evaluation lists the jobs that a deploy doesn't wait for.

Upgrade every worker before using `deploy_gate_exempt`, because older workers reject the key.
`garimpo-worker validate-config` and `run-local` don't check this rule.

Set `junit_reports` on a step to show its test results on the run page and in the GitHub check, for
example `junit_reports = ["target/nextest/default/junit.xml", "packages/**/junit.xml"]`. Paths are
relative to the repository root. `*` matches within one path segment and `**` matches any number.

Set `artifacts` on a step to keep files from its workspace. The run page lists them for download
for 30 days. A later step that lists the producer in `needs` can fetch them before it runs:

```toml
[[steps]]
name = "build"
command = "cargo build --release"
artifacts = [
  { name = "dist", paths = ["target/release/app", "assets"] },
  { paths = ["logs/**/*.log"], when = "on_failure" },
]

[[steps]]
name = "smoke"
needs = ["build"]
command = "./imported/target/release/app --version"
download_artifacts = [{ from = "build", name = "dist", path = "imported" }]
```

Artifact paths use the same wildcards as `junit_reports`, and a path to a directory includes its
files. `when` is `"on_success"` by default and can be `"on_failure"` or `"always"`. A named
artifact that holds a directory or several files is stored as one `.tar.zst` archive. Other files
are stored one by one. Downloads keep the paths relative to the repository root and the executable
bit, and write below `path` when you set it. Without `name`, a download fetches every artifact from
the latest attempt of the source step. The step fails if there is nothing to download, or if it
passed but its artifacts could not be stored. An attempt can store 64 artifacts of up to 16 MiB
each, and an archive can hold 128 MiB before compression. Symbolic links and `.git` are left out.

Add a `matrix` table to run one step for every combination of values:

```toml
[[steps]]
name = "test"
arch = "{matrix.arch}"
command = ["cargo", "test", "--profile", "{matrix.profile}"]
[steps.matrix]
arch = ["x86_64-linux", "aarch64-darwin"]
profile = ["dev", "release"]
exclude = [{ arch = "aarch64-darwin", profile = "release" }]
include = [{ arch = "x86_64-linux", profile = "bench" }]
```

This creates `test/x86_64-linux/dev`, `test/x86_64-linux/release`, `test/aarch64-darwin/dev` and
`test/x86_64-linux/bench`. Names list the values in alphabetical order of their keys. To choose the
names yourself, put placeholders in `name`. Placeholders also work in `needs`, `when.branch`,
`when.paths`, `when.schedule`, `arch`, `labels`, `env` values, commands, the container `image`,
`junit_reports`, `artifacts` and `download_artifacts`. In `download_artifacts`, `from` must name one
step, not a whole matrix.

An `include` entry adds its extra keys to every combination that matches its dimension values. If
none match, it adds a new combination. Use `needs = ["test"]` to wait for the whole matrix or
`needs = ["test/x86_64-linux/dev"]` for one step. A matrix with placeholders in `name` has no group
name to depend on. After expansion, `ci.toml` can hold 256 steps and each step can need up to 64
jobs.

By default, `when.status = "on_success"` requires successful dependencies. Use `"on_failure"`
to run after at least one dependency fails, or `"always"` to run after all dependencies finish
regardless of outcome. A skipped failure hook does not trigger another failure hook. Branch and
event filters still apply to the step and its dependencies.

Set `when.paths` to run a step only when certain files change:

```toml
[[steps]]
name = "ios"
labels = ["macbook"]
command = "./scripts/ios.sh"
when.paths = ["ios/**", "core/**/*.rs", "!**/*.md"]
```

The step runs if at least one changed file matches. Patterns are relative to the repository root and
use the same wildcards as `junit_reports`, so write `ios/**` for everything in a directory and
`**/*.rs` for every Rust file. Garimpo rejects braces and patterns such as `**.rs`. An entry that
starts with `!` leaves files out, wherever it is in the list, and at least one entry must not
start with `!`. Deleted files count, and a renamed file counts under its old and its new path.

A pull request is compared with the merge base of its head and target branch, so changes made only
on the target don't count. A push is compared with the previous tip. The step runs if there is
nothing to compare with: a new branch or tag, a manual or scheduled run, a base commit that can't be
fetched, or a run on your own machine with `garimpo-worker run-local`.

Garimpo checks the paths while it plans the run, so a step that doesn't match never waits for a
worker. It shows as skipped on the run page and in its GitHub check, and `garimpo / all` can still
pass. Steps that need it are left out of the run, as they are for a step that `when.event` or
`when.branch` filters out.

Flake checks take `event`, `branch` and `paths` too, under `[nix.when]`.
[Conditions for flake checks](docs/worker.md#conditions-for-flake-checks) has the rules.

Pushes and pull requests share one run and one set of GitHub checks per project and head commit.
Use `garimpo / all` for the aggregate check. If a run fails, use the rerun button to retry it.
If the only run was cancelled, the next eligible delivery starts a fresh run. Later deliveries
reuse that replacement even if you rerun the original. Manual and scheduled runs stay independent,
as do runs requested directly through the API.

A push to the default branch doesn't repeat what its pull request already passed on the same git
tree. Steps that declare secrets, keep artifacts or run only on pushes still run, and so do the Nix
builds of a project with a cache. The step's definition, architecture, labels and `GARIMPO_BASE_SHA`
must be the same too. Garimpo can't see that a step acts differently on the default branch, so give
such a step `when.event = ["push"]`. See
[the rule](docs/security-policy.md#results-reused-from-a-pull-request) and
[how to turn it off](docs/gitops-runbook.md#reuse-pull-request-results).

Workers take eligible CI jobs from gating projects before those from shadow projects.
Within each group, pushes get high priority. For pull requests, GitHub's `sender.type`
decides the priority. A person (`User`) gets normal priority even on a bot's pull request.
Once a person has pushed to an open pull request, later pushes by a `Bot` or an unknown sender
type to that pull request keep normal priority while the pull request stays open; closing or
reopening it resets that state. A pull request that only bots have pushed to stays low priority.
A project can [raise the runs that people start on its pull
requests](docs/gitops-runbook.md#raise-the-priority-of-pull-requests) to high priority.
The first delivery that creates a shared run sets its priority. Later deliveries leave it
unchanged.

Within a priority, the run with the [least expected work
left](docs/design/002-slots-and-runs.md#expected-work-left) goes first. After 45 minutes in the
queue, a job goes ahead of those runs, and can move ahead of higher-priority work. Priority never
interrupts a running job.

A newer commit on the same ref cancels pending webhook runs. On the default branch, a run
that has already started finishes. On other refs, workers stop superseded jobs when they renew
their leases. A shared run stays live while another ref still points to its commit. Cancelled
GitHub checks identify the replacement run.

On default-branch pushes, a step with secrets can opt in to being skipped while queued
when a newer push has the same opted-in step ready. Add
`env = { GARIMPO_SKIP_IF_NEWER_READY = "true" }` to that step in `ci.toml`.
Garimpo follows GitHub push SHAs across intervening runs, excluding direct API requests.
A lease request skips up to 16 steps. The next request continues through the queue.
If the history is incomplete, cyclic or exceeds 4,096 entries, the older step stays eligible.
Unfinished checks and failed requirements also leave it eligible. A newer deploy
that already started or succeeded also replaces a waiting one. Workers finish any step
they already leased. Skips link to the replacing run and count as passing for `garimpo / all`.
Leave the setting off for steps that must run on every commit.

When GitHub sends the previous tip in `before`, Garimpo can recognize a reset to an earlier
commit and ignore a delayed update to the current tip's immediate predecessor. Without this
history, new runs follow delivery order. A repeated delivery for a ref already associated with
a run can then cancel only runs with lower IDs.

GitHub does not resend a failed delivery. Every minute, starting when it boots, Garimpo asks GitHub
for the App deliveries that got no answer or a 5xx, and processes the ones it has no record of. The
same trust, ordering and deduplication rules apply. GitHub keeps deliveries for three days, so a
longer outage needs a new push. The App needs no extra permission.

The first eligible delivery determines the ref, event filters and comparison base. History steps
receive the PR target SHA or the push's previous tip in `GARIMPO_BASE_SHA`. A new branch or tag
has no previous tip. If a push runs first, a later PR at that commit skips PR-only steps and
keeps the push's base, so `when.paths` compares with the push's previous tip. This also applies to
tags. A tag pushed after a PR at the same commit won't run tag-only steps. Put required checks in
steps that run for every eligible event.

If your integrations watch `garimpo (push) / all`, switch them to `garimpo / all`. Completed
checks from older versions keep their original names. Push a new commit if a PR reuses an old
push run and the required check is missing.

See the [GitOps Runbook](docs/gitops-runbook.md) for the full `projects.toml` reference and machine enrollment commands.

## Build status badges

`GET /badges/{slug}.svg` on `WEBHOOK_SOCKET` (port 8081) returns an SVG for a public
project's latest run on its default branch. The badge shows `unknown` until that branch
has a run. Pull requests and other refs do not count. Send no request body or query string.
The listener ignores all query parameters, including `branch` and `token`. Private projects,
unknown projects and invalid slugs all return the same 404.

The public listener reserves one separate database connection per pod for badge reads.
Before upgrading, check that PostgreSQL allows at least 91 usable connections across
two pods and a command. The server previously required 89.

Set the web app's optional `GARIMPO_PUBLIC_BADGE_URL` to the public HTTP(S) origin
(`https://garimpo-hooks.lorenzo.sh` in production), without credentials, a path, query or
fragment. The project page uses that origin for the preview and copyable Markdown. The
badge links to the default branch's commit history on GitHub. Without a valid origin the
page hides the public badge.

For installations where the web app can reach `REST_SOCKET` (port 8080), set
`GARIMPO_REST_URL` to its HTTP(S) origin to enable private badges through the web app.
The REST endpoint accepts an optional `branch` and requires the project's scoped `token`
for private projects. Anyone with the token and access to the proxy can read that status.
Keep private snippets private. Leave this variable unset to hide private badges.

## MCP access

Connect to `/mcp` on `MCP_SOCKET` with a bearer token. Mint a separate token for each agent.
Use `--scope read` for inspection or `--scope write` to include the four actions below.
Use `--scope analyst --project <slug> --ttl 4h` for an agent that studies one project: it reads
that project's CI and its metrics, logs, and traces. See [docs/mcp.md](docs/mcp.md).

```sh
garimpo admin mcp-token create --name ci-repair --scope write --ttl 7d
garimpo admin mcp-token list
garimpo admin mcp-token revoke --name ci-repair
```

| Tool | String arguments | Effect |
| --- | --- | --- |
| `trigger_run` | `project` (slug or public ID), `ref` (branch or full SHA) | Start CI |
| `rerun_job` | `job_id` (numeric or public ID) | Requeue an eligible job |
| `cancel_run` | `run_id` (numeric or public ID) | Cancel an active run |
| `acknowledge_crash` | `artifact_id` (public ID from `list_crashes`) | Acknowledge one crash |

Each action returns the affected `run_id`. Reruns require an enabled project and, when the job
has a target, an enabled target. Triggers and reruns share a rolling budget of ten
successful calls per token per hour. Set `MCP_RUNS_PER_HOUR` to a positive integer to change it.
The server seals the token name, tool and arguments in the admin log and records a result code.
The run page shows the 50 most recent successful actions with the agent's name.

A trigger requires an enabled project, GitHub App access and a configured webhook.
Garimpo checks the repository ID and ref on GitHub, pins the commit and uses the same initial
job as a push. It requires a signed branch push for that commit in the project repository.
For a branch, the push must match the branch too. The sender must still appear in both
`GITHUB_TRUSTED_SENDERS` and the project's trusted authors. Push records start at deployment.
Older commits without a record are refused.
An explicit SHA uses `refs/commits/<sha>` to avoid branch deployment rules.

## Documents

- [2026-12-12 Merged CI Audit & Architecture Findings](docs/audit-2026-12-12.md) — empirical data across active repos, root causes (merged from both Antigravity and Claude Code analyses), option comparison, and execution roadmap.
- [Product rename checklist](docs/rename-checklist.md)
- [ADR-003: This repo becomes `garimpo` and takes over the standalone `garimpo` project](docs/adr-003-garimpo-takeover.md) — naming, mapping of old `garimpo` concepts to this repo's issues, crate-by-crate port plan, schema merge, and what happens to each open old `garimpo` issue.
- [GitOps Runbook: Projects and Machine Enrollment](docs/gitops-runbook.md) — adding/removing repos in `projects.toml`, minting CLI pairing tokens, enrolling homelab/NixOS/darwin workers, re-pairing after state-dir loss, and revoking machines.
- [Loops](docs/design/009-loops.md) — standing questions about a project: an agent suggests changes with evidence and options, and a person starts each one from the inbox.
- [Loop templates](docs/design/011-loop-templates.md) — starting points for loops on UX, accessibility, speed, competitors, growth, copy and engineering, each with a recorded run.
- [Design canvas](docs/design/010-design-canvas.md) — a loop redesigns a page: screenshots and variants side by side, comments, revisions, accessibility checks, and the picked one becomes an issue.
- [Prepare commands](docs/design/012-prepare-commands.md) — how the deploy worker builds what a step deploys while the checks still run, without its secrets.
- [Merge queue](docs/design/013-merge-queue.md) — a proposal, of which only the rules are built: one line per project, up to 4 pull requests tested with one CI run, three ways to land them, and the steps to build it.
- [Analyst runner](docs/analyst.md) — agents on your own subscription that propose probes and explain findings: opt-in, budgets, verification, and how to run `garimpo-analyst` on a machine or in a cluster.
- [Integrations](docs/integrations.md) — what an agent may read about a project: its database, GitHub repository and website, with saved queries, budgets, masking and a log, and what you must provide for each.
- [Observability](docs/observability.md) — OTel metrics, labels, histogram buckets, and local inspection with `dev lgtm`.
- [`garimpo-worker` container image and Kubernetes deployment](docs/worker.md) — self-contained OCI image layout outside `/nix/store`, homelab-2 pod manifest over `github-runner-nix-daemon`, and local verification runbook.

## Execution Order

See GitHub Issues for active tracking:

1. **Unblock private repos** — fix GitHub Actions billing/spending limit.
2. **Immediate workflow fixes** — fix `**/*.rs` cache-key busting, cache `mutants` builds, and
   stop over-fragmenting VMs.
3. **Move batch fuzzing & full mutants to `garimpo`** — immediately cut `scaffold` (~273 min/run fuzz) and `serialmint`/`garimpo`/`elo` (60–90m mutants).
4. **Scale & harden `homelab-2` self-hosted runners** — persistent warm `/nix/store`, right-sized resources, multi-repo runner strategy (free GitHub Org vs. JIT webhook spawner), and strict fork-PR security guardrails.
5. **Unify Rust + Nix CI across all repos** — evaluate reusable workflows + shared Nix CI flake vs. `buildbot-nix` vs. custom Nix-native GitHub Checks daemon.
6. **Optional desktop idle overflow & multi-arch (`lune`)** — keep workstation untouched during work hours; evaluate idle/off-hours `garimpo` capacity and MacBook remote builder for `aarch64-darwin`/`aarch64-linux`.

## License

garimpo is licensed under the [Apache License 2.0](LICENSE). [NOTICE](NOTICE) lists the
third-party work in this repository and its licenses.
