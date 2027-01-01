# `garimpo-worker`

`garimpo-worker` is the pull-based worker agent that pairs with `garimpo`, leases jobs, checks out commits over HTTPS with `git`, and runs the configured command (by default `nix flake check -L`).

## Binary cache uploads

Garimpo serves a read-only HTTP substituter for each named cache. The server signs
narinfo responses with a per-cache Ed25519 key sealed in Postgres. The worker receives
the URL and public key in its job lease. Neither the signing key nor an upload token
goes into a job.

### Server setup

When upgrading, drain workers and stop old server instances before migrating.
The migration drops a worker capability column that older servers read.
Upgrade workers before resuming jobs so their upload requests include the lease ID.

Set the following on the Garimpo server. The example uses a private cluster service
for workers and a separate HTTPS endpoint on the tailnet for developers.

```sh
CACHE_DIR=/var/lib/garimpo/cache
CACHE_SOCKET=0.0.0.0:8083
CACHE_URL=http://garimpo.default.svc.cluster.local:8083
CACHE_MAX_BYTES=107374182400
CACHE_TARGET_BYTES=85899345920
CACHE_MAX_AGE_DAYS=14
CACHE_MACHINE_MAX_AGE_DAYS=3
CACHE_MACHINE_MAX_BYTES=10737418240
```

Mount a persistent volume at `CACHE_DIR`. The server uses hard links and file locks
on that volume. `CACHE_SOCKET` enables HTTP. Set `CACHE_URL` to the HTTP(S) origin
reachable by **the Nix daemon** when binding a wildcard address or using a proxy.
Otherwise Garimpo advertises the concrete listener address. Keep the cache listener
private. Anyone who can reach it can read build outputs. Route the tailnet HTTPS
endpoint to this listener, preserving `/cache/<name>/` and allowing GET and HEAD.
Allow the daemon through network policy and restrict ingress to workers and the
tailnet proxy.

In [projects.toml](gitops-runbook.md#field-reference), set `cache = "main"` under
`[defaults]` or an individual project. An empty project value disables inheritance.
A project allowed to publish can supply paths to all consumers of that cache.
Daemon settings apply to every job on the host, including projects that disable
uploads. Use separate Nix daemons and stores for mutually untrusted producers.
Separate cache names alone cannot isolate paths already in the local store.

### Pinning the signing key before deployment

To configure clients before the first lease, generate one key with
`nix key generate-secret --key-name main`. Pipe the output directly to your
secret manager and derive the public key with `nix key convert-secret-to-public`.
Mount the secret as a read-only file on the server and set `CACHE_SIGNING_KEY_FILE`
to its path. Keep the secret off workers and out of the Nix store. Set the same
variable for `garimpo admin cache import` if you import before the first server
boot. Both startup and import use the file for the cache named in the key, seal
the seed in Postgres on first use and reject a conflict with the stored key.
Removing this setting leaves the stored key in use.

### Workers and developers

The first lease with an advertised cache creates a random key if needed. You can also
initialize a cache with `garimpo admin cache import main /nix/store/…`. Get the public
key from `garimpo admin cache public-key main` on the server. Back up the database,
sealing keys and cache volume together.

The worker supplies the leased substituter and key to Nix in a job-specific
`NIX_CONFIG`, including for pull requests. It keeps signature verification enabled.
Use an authenticated private connection to the control plane. For a multi-user Nix
daemon, also install the URL and public key on the daemon host so unprivileged
workers can substitute. Both NixOS and nix-darwin worker modules support this.

```nix
services.garimpo-worker.caches = [
  {
    url = "https://cache.example.ts.net/cache/main";
    publicKey = "main:<base64 from the server>";
  }
];
```

For a standalone daemon or developer machine, add these settings to `nix.conf` with
the appropriate reachable URL and the same public key, then restart the daemon.

```ini
extra-substituters = https://cache.example.ts.net/cache/main
extra-trusted-public-keys = main:<base64 from the server>
```

Keep the [upstream caches](#upstream-caches) configured too. Nix includes
`cache.nixos.org` unless you replace `substituters`.

Verify a published store path on a second machine with
`nix build --no-link --max-jobs 0 /nix/store/…`, which fetches from every configured
cache and builds nothing. `nix copy --from` needs the whole closure in one cache, so it
fails for a path that refers to an upstream one.

Check the endpoint with `curl -fsS https://cache.example.ts.net/cache/main/nix-cache-info`.

If the connection drops partway through a download, Nix continues from where it stopped.
Its `download-attempts` setting limits how many times it tries.

### Upstream caches

Workers don't upload a path that an upstream cache already signs. By default, the only
upstream of a cache is `cache.nixos.org`. The server keeps the setting per cache and
sends it in each lease. Show or replace it on the server:

```sh
garimpo admin cache upstream main
garimpo admin cache upstream main \
  cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY= \
  "example-1:<base64 public key>"
garimpo admin cache upstream main --none
```

The second command replaces the whole list, so repeat the keys to keep. A cache accepts
up to eight keys with distinct names, none of them its own. `--none` makes workers
upload whole closures again. The cache must exist first.

The worker checks the Ed25519 signature over the path, NAR hash, NAR size and references
that Nix reports. It uploads a path whose upstream signature is false or altered, and a
path built locally that has no signature. The job log says how many paths were left to
upstream, with their unpacked size.

A published path can therefore refer to paths that only an upstream cache has. Every
client needs each upstream's URL and key next to Garimpo's. Check them all before adding
a key: Nix daemons, developer machines, builder VMs and other CI. If an upstream later
deletes a path, clients must build it.

To stop using an upstream, remove its key here before removing it from the clients. The
next successful push then uploads the missing paths of its closure. Closures published
before that still need the upstream. `garimpo admin cache import` always stores the whole
closure.

### Publication and cleanup

An enabled project grants uploads on pushes to its default branch and any explicitly
listed `cache_push_branches`. Pull requests, tags, manual and scheduled runs, batch jobs,
[steps with secrets](#steps-with-secrets) and local runs cannot publish. They add nothing to
the cache, so they never fill it up. What they download counts as used and stays longer.

Once a command succeeds, the worker discovers Nix outputs, queries the cache
for missing closure paths, and streams only those NARs over gRPC while renewing its
lease. Garimpo [checks the lease](security-policy.md#garimpo-cache-uploads) and
publishes staged paths in the successful job completion transaction. An upload
failure appears in the worker log and leaves the command result intact.

Garimpo checks retention at startup and hourly. The defaults above expire NARs after
14 days without a download or successful publication and evict least recently used
NARs when compressed usage exceeds 100 GiB. A cleanup that crosses this threshold
aims for 80 GiB. `CACHE_TARGET_BYTES` defaults to 80% of `CACHE_MAX_BYTES` and must
be between zero and one byte below the maximum. Identical NARs count once across
caches. A live download holds a shared file lock until its response body drops.
Cleanup can stop advertising that NAR immediately. The orphan sweep unlinks the
file once the lock is free.

To see what fills the cache, look for `finished pushing trusted build outputs` in the logs of
all workers. Each line has the `project`, the `run_id` and `bytes_uploaded`. An upload that
fails partway logs `pushing build outputs to garimpo cache failed` instead, without a size.
The paths it sent before that are still published if the job completes.

Active uploads and each project's newest successful default-branch cache closure
are protected, even if all paths were cache hits. Rerunning a job keeps the previous
closure pinned until a successful replacement. Protected data can exceed the limit.
Allow extra space for it and for in-flight transfers. Evicting a dependency removes
the narinfos that require it, except when an [upstream cache](#upstream-caches) signs the
dependency.

Cleanup also checks signatures on the server, to find stored paths that an upstream signs.
It doesn't protect them as part of a closure, and downloads don't extend their life. They
expire `CACHE_MAX_AGE_DAYS` after upload, or earlier if space runs out. The `upstream`
field of the cleanup log counts the paths newly recognized.

Each pass removes up to 65,536 NARs from the index and
also checks the disk for files left by interrupted transfers or failed commits.
The cleanup log reports indexed compressed bytes after each pass and warns when
they still exceed the high watermark. Check volume usage separately for temporary
files and downloads awaiting cleanup.

### Builds from a registered machine

A machine that you trust, such as your desktop, can publish what its own Nix daemon built.
CI then downloads those paths instead of building them again. This is off until you register
a machine. Read the [trust it needs](security-policy.md#builds-from-registered-machines)
first: a check can then pass, on `main` too, without running on a CI worker.

Only Nix builds are shared. Steps in `ci.toml` still run. If a source file changes, the
affected checks get other store paths, and CI builds them.

#### Register a machine

1. On the machine, as root, make a key and have the daemon sign with it. Give each machine
   its own key name, not the name of a cache:

   ```sh
   install -m 600 /dev/null /etc/nix/desktop-1.secret
   nix key generate-secret --key-name desktop-1 > /etc/nix/desktop-1.secret
   nix key convert-secret-to-public < /etc/nix/desktop-1.secret
   ```

   ```ini
   secret-key-files = /etc/nix/desktop-1.secret
   trusted-users = root
   sandbox = true
   ```

   Restart the daemon. It signs what it builds from then on, not what it built before or
   downloaded. Keep your own user out of `trusted-users`, since a trusted user can make the
   daemon sign a result that it didn't build.
2. On the server, register the public key:

   ```sh
   garimpo admin cache machine add desktop "desktop-1:<base64 public key>"
   garimpo admin cache machine list
   ```

There is no upload token. The server accepts a path only with a valid signature by the
machine's key over its store path, NAR hash, NAR size and references, and only if the
uploaded bytes have that hash.

#### Publish

Run this as any user, in a checkout whose checks are built:

```sh
nix flake check
garimpo-worker publish --server http://garimpo:50051
```

Without arguments it publishes the checks of the flake in the current directory that are
already built, with their closures. It evaluates the flake and never builds a check. It also
takes store paths, `./result` links and installables, such as `.#app`, and
`--flake-checks <ref>` for another flake. `--machine` defaults to the host name and
`--cache` to `main`.

It leaves out what an [upstream cache](#upstream-caches) signs, what the server already has
and what the machine's key didn't sign. Sources copied to the store are never signed. CI
makes those itself when it evaluates the flake.

`--detach` returns at once with status 0 and uploads in the background, at low priority and
one upload at a time. A failure goes to `~/.local/state/garimpo/publish.log` only, so a
`pre-push` hook can't fail or wait:

```sh
#!/bin/sh
garimpo-worker publish --server http://garimpo:50051 --detach || true
```

If CI starts before the upload ends, it builds what it can't download yet.

#### What clients see

Each machine has its own substituter, `<CACHE_URL>/cache/<name>/machines/<machine>`. Its
narinfos carry only that machine's signature, never the cache's, and the paths don't appear
under `/cache/<name>`. A client therefore uses a machine's builds only if it trusts that
machine's key. Nix prefers the cache over its machines.

Workers get the URL and key of each active machine in the job lease and pass them to Nix in
the job's `NIX_CONFIG`. As for the cache itself, the daemon accepts them only from a worker
that is in its `trusted-users`. Otherwise, add both to the daemon's own settings. Deploy
workers get none of this. Other clients, such as the CI that publishes images, don't use a
machine's builds unless you add its key there.

The job log names the machines that a job may download from, and afterwards lists the paths in
the closure of its outputs that a machine built. This also covers paths that an earlier job
left in the worker's store. Nix can accept a check that is in a cache without downloading it;
the log names the machine then too. Build-time dependencies that aren't in that closure only
show up in Nix's own `copying path … from …` lines.

Workers don't upload a machine's paths to the cache, and the server refuses them there. What
CI builds itself with such a path as an input is a CI build, and is uploaded as one.

#### Retention

Machine uploads expire `CACHE_MACHINE_MAX_AGE_DAYS` after the upload, even if CI uses them.
The default is 3 days, or `CACHE_MAX_AGE_DAYS` if that is less, and it can't be more. They have
their own limit, `CACHE_MACHINE_MAX_BYTES` (10 GiB by default), on top of `CACHE_MAX_BYTES`, so
they never push out uploads from `main`. Size the volume for both. The server refuses uploads
above the limit, and the hourly cleanup removes the oldest until 80% of it is in use.

#### Revoke a machine

```sh
garimpo admin cache machine revoke desktop
```

The server then refuses the machine's uploads and stops serving its earlier ones at once. The
next cleanup deletes them. A revoked key can't be registered again: make a new one, under a new
key name.

Nix keeps what it already downloaded. A job whose outputs contain a path of a revoked machine
fails, with a command that deletes it, or the first 20 if there are more. If the worker can't
read the outputs' signatures, the job log says so and the job keeps its result. To remove everything the machine built, and what was
built with it, run this on each worker's host, as root:

```sh
nix path-info --all --json | jq -r 'to_entries[]
  | select(any(.value.signatures[]?; startswith("desktop-1:"))) | .key' |
  xargs -r nix-store --query --referrers-closure | sort -u | xargs -r nix-store --delete
```

This finds runtime references only. If the machine may have been compromised, also delete what
CI built with its paths as build inputs, in the workers' stores and in the cache.

## Server restarts

A lease lasts 180 seconds by default (`--lease-ttl-secs`) and the worker renews it every
10 seconds. After a connection failure the worker retries after 1, 2, 4 and then 5 seconds
until it succeeds or the lease expires. With a shorter lease the delay never exceeds the
usual renewal interval. A job that ends while garimpo is unreachable keeps reporting its
outcome for up to 120 seconds.

When a server becomes leader it waits 45 seconds before processing expired leases. It still
marks silent workers offline during that time. The grace period delays requeuing jobs or
ending them as `worker_lost`. Workers must still renew before expiry to keep their jobs.

A lost lease counts as an infrastructure failure, so a CI job (`nix_eval`, `nix_build`, and `step`)
gets [automatic retries](#automatic-retries) after one, even when `max_attempts` is `1`. When it
can't be retried any more, the job ends as `worker_lost` and its summary names the workers it was
lost on. Jobs belonging to a cancelled run are never requeued. Batch jobs (`fuzz` and `mutation`)
requeue only while `attempt < max_attempts`.

## Automatic retries

Garimpo reads [why a job failed](ci-insights.md#why-jobs-failed) and retries only what a second try
can fix:

| Cause | Retries |
| --- | --- |
| `infrastructure` | Up to 2, at once, on another worker if one can take the job |
| `network` | Up to 2, after 30 seconds and then after 2 minutes, on any worker |
| `code`, `dependency`, `deploy`, `timeout`, `unknown` | None |

The two retries are for the job, whatever the mix of causes and lost leases. They don't need any
setting. After a lost lease, they add to `retries` or `max_attempts` of a step. After any other
failure, they add to them only when those leave no attempt. A step with `retries` or `max_attempts`
still uses its other attempts for any cause, with its own waits. Fuzz and mutation runs get no
automatic retries.

**Steps with side effects.** A step that had already started runs again only if that is safe. A step
without `secrets` is safe unless it says `safe_to_retry = false`. A step with `secrets`, like a
deploy, isn't safe unless it says `safe_to_retry = true` or sets `retries`. A step whose worker was
lost before it started always runs again. The [README](../README.md) has the setting.

A worker that shuts down, or stops a job to free its machine, gives the job back. The job then runs
again without using a retry or the budget below, and its page lists the attempt as given back. A
step that had started and isn't safe ends as `worker_lost` instead.

**Budget.** A run gets at most 20 automatic retries, and a project at most 60 in one hour, so a
broken worker or service doesn't fill the queue. After that, a job fails as usual.

When the budget or the side effects of a step stop a retry, the summary of the job says so. The run
turns red only when the last attempt fails. The run's page and `get_run` in [MCP](mcp.md) show each
earlier attempt with its cause and worker, and
[`garimpo_jobs_completed_total`](observability.md#domain-ci-queue-worker-and-github-metrics) counts it.
[CI insights](ci-insights.md#runs-that-a-retry-saved) says how to measure what the retries save.

For 5 minutes after an infrastructure failure, the worker that failed takes the job again only if no
other worker can. To send these retries to a reliable machine, mark that worker as a fallback:

```sh
garimpo admin worker update --machine homelab-2 --fallback
```

Clear the flag with `--no-fallback`, or change it on the Machines page: Edit, then **Fallback
worker**. A CI job requeued after a lost lease goes only to a
fallback worker that matches its architecture, labels, capabilities, and code rule while such a
worker is online, not paused, and accepting work. After another infrastructure failure, that holds
for the same 5 minutes. If no matching fallback worker is online and accepting work, any matching
worker can lease it so the job never gets stuck.

[Log uploads](#log-uploads) are retried for a shorter time than outcomes, so a long
restart can leave a gap in a job's log.

Stopping a worker while garimpo is unreachable can also take about two minutes, because
the worker keeps trying to release its leases. A shorter stop grace period
(`timeoutStopSec` in the Nix modules, 45 seconds by default, or
`terminationGracePeriodSeconds` on Kubernetes) ends those attempts, and the leases then
have to expire.

## Conditions for flake checks

Every flake check runs in every run, unless `ci.toml` limits it under `[nix.when]`:

```toml
[nix.when."checks.{system}.quickstart"]
event = ["push", "schedule"]
branch = ["main"]

[nix.when."checks.{system}.nixosWorkstationBatch"]
paths = ["nix/modules/**", "worker/**"]
```

`event`, `branch` and `paths` mean the same as [in a step's `when`](../README.md), and a check runs
only if it meets all that are set. `branch` never matches a pull request.

- **A push to the default branch runs every check**, whatever `[nix.when]` says. `main` stays the
  full gate, and a deploy still waits for every check. The exception is a fast-forward to a commit
  that already ran for a pull request, a tag or another branch: garimpo reuses that run, with its
  skipped checks and without a deploy. GitHub's merge buttons make a new commit, so they always get
  a full run.
- **When in doubt, a check runs.** `paths` skips nothing if the worker has no base commit to compare
  with or can't fetch it. Manual and scheduled runs have no base commit.
- **A skipped check counts as passed** for `garimpo / all`. The run page and its own GitHub check
  show it as skipped, with the condition that it didn't meet, and the log of the evaluation lists
  it. A check that was cancelled for any other reason still fails `garimpo / all`.
- **A step that needs a skipped check is left out of the run**, as when it needs a skipped step.
- Rerunning a run doesn't run its skipped checks.

A name matches like one under [`nix.timeout_secs`](../README.md), so it can also name one of the
`extra_outputs`. At most 256 names can have a condition. The evaluation fails if a name matches no
check and no extra output. If the name is for another system, such as `checks.aarch64-darwin.ios`
on Linux, the log only mentions it, so write the system out for a check that only one system has.
`garimpo-worker eval-nix` and `run-local` also fail on an unknown name. `validate-config` can't find
one, because it doesn't evaluate the flake.

Garimpo still evaluates a skipped check, so a condition saves its build and not its evaluation.
`run-local` applies `event` and `branch`, but not `paths`. It reads the default branch from
`garimpo.toml`, or takes `main` if there is no such file.

Upgrade the server and every worker before using `[nix.when]`. Older workers reject the key, and an
older server refuses the skipped checks that a worker reports.

## Step environment variables

The worker sets these variables in every step, including steps in a container sandbox:

| Variable | Value |
| --- | --- |
| `CI`, `GARIMPO` | `true` |
| `GARIMPO_EVENT` | `push`, `tag`, `pull_request`, `workflow_dispatch` or `schedule` |
| `GARIMPO_SCHEDULE` | Name of the `[[triggers.schedules]]` entry that started the run, if it has one |
| `GARIMPO_REF` | Full ref, such as `refs/heads/main` or `refs/pull/74/head` |
| `GARIMPO_REF_NAME` | The ref without `refs/heads/` or `refs/tags/`; other refs stay whole |
| `GARIMPO_SHA` | Commit that the run tests |
| `GARIMPO_BASE_SHA` | Pull request target or the push's previous tip, when there is one |
| `GARIMPO_PR_NUMBER` | Pull request number, only in pull request runs |
| `GARIMPO_RUN_ID`, `GARIMPO_JOB_ID` | Public ID, or the numeric ID if there is no public one |
| `GARIMPO_JOB_NAME` | Job name |
| `GARIMPO_JOB_ATTEMPT` | Attempt number, starting at 1 |
| `GARIMPO_ACTOR` | GitHub login that started the run |
| `GARIMPO_REPOSITORY` | `owner/repo` |
| `GARIMPO_PROJECT_SLUG` | Project slug in garimpo |
| `GARIMPO_DEFAULT_BRANCH` | Default branch, such as `main` |

A variable without a value is unset, not empty. `garimpo-worker run-local` sets only `CI`,
`GARIMPO`, `GARIMPO_EVENT`, `GARIMPO_REF` and `GARIMPO_REF_NAME`, and its `GARIMPO_REF` is the
branch name as you pass it or as Git reports it. With `--event schedule --schedule <name>` it also
sets `GARIMPO_SCHEDULE` and runs the steps of that schedule.

The `GARIMPO_*` names in this table are reserved. A `ci.toml` that uses one as a step `env` key or
a secret name is invalid. Anyone who can open a pull request or push a branch can choose some of
these values, so quote them in shell commands.

## Step summaries and annotations

A step can append Markdown to `$GARIMPO_STEP_SUMMARY` or its alias `$GITHUB_STEP_SUMMARY`.
For separate reports, write files such as `warning.coverage.md` or `success.deploy.md` under
`$GARIMPO_ANNOTATIONS_DIR`. A JSON file can also supply `context`, `style` and `markdown`.
Use `info`, `success`, `warning` or `error` for the style. Keep credentials out of reports.

The worker reads regular files up to 1 MiB each, ignores linked files and skips the annotation
directory if it contains more than 128 entries. It processes filenames in sorted order and keeps
up to 64 contexts and 2 MiB of Markdown per job. A nonempty step summary reserves the
`step-summary` context and counts toward both limits. Requeuing a job clears its annotations.

The server serializes uploads under the run lock and rejects a batch that would exceed
512 contexts or 2 MiB of Markdown across the run. Replacing a context counts only its new size.
These aggregate limits rely on the worker RPC as the only writer. The worker logs an upload
failure and keeps the step result. The condensed check summary has a separate 65,535-byte limit.

## Log uploads

The worker sends each log chunk with its offset in the output of the current lease.
Garimpo stores a chunk once: a repeat succeeds without writing, and it refuses a gap
the worker did not declare or an overlap that differs. A failed upload, including one
whose commit outcome is unknown, can therefore be retried: up to 6 attempts within
45 seconds. Meanwhile the worker buffers up to 4 MiB of new output and drops the rest.

When an upload runs out of attempts or the buffer overflows, the next chunk declares
the loss. Garimpo then writes `N bytes of log were lost to a failed upload` with the
number of bytes it does not have. If the job ends first, the buffered rest gets one
last attempt of up to 10 seconds. Bytes lost at the very end appear only in
`garimpo.worker.log.bytes_lost`, which can also count bytes that did arrive when the
answer to the last attempt was lost.

Each lease says whether the server stores chunks by offset. Against an older server
the worker sends no offsets and tries each upload once. An older worker sends no
offsets, and garimpo appends its chunks as they arrive.

## Time limits

The worker limits the wall time of each attempt. At the limit it stops the job's processes, so the
Nix daemon drops the build, and reports the job as `timed_out`. That frees the slot.

| Job | Default limit | p99 of 30 days | Slower than 30 minutes |
| --- | --- | --- | --- |
| Flake check | 45 minutes | 12.0 minutes | 0 of about 14,400 |
| Other flake output | 45 minutes | 10.6 minutes | 2 of about 2,000 |
| Step in `ci.toml` | 30 minutes | 9.3 minutes | 0 of about 5,100 |
| Evaluation | 30 minutes | 1.3 minutes | 0 of about 3,100 |

A default is three times the p99, rounded up to 15 minutes, and at least 30 minutes. The numbers
are from `garimpo_job_run_duration_seconds` on 2026-12-22, interpolated within its buckets. They
leave out jobs that ended within a second, which are mostly cached, and the retired
`nix-flake-check` step, which built a whole flake. Two outputs took between 30 and 60 minutes, so
give an output that may take that long its own limit.

- `nix.timeout_secs` and a step's `timeout_secs` [set a limit per job](../README.md). The limit of
  an evaluation is fixed, and each `nix-eval-jobs` call in it also stops after 10 minutes.
- The limit of a build covers its checkout and the tries after a network failure. The limit of a
  step starts after its checkout. Uploads of a finished job's outputs have their own limits.
- `--job-timeout-secs`, 3 hours by default, caps every limit. It is the only limit of the worker's
  own command, which runs for a project without `ci.toml` and may build a whole flake.
- Fuzz and mutation runs use the duration of their slot instead.

## Network failures

A job that fails only because Nix couldn't download something, or because `cargo deny` couldn't fetch
its advisory database, is tried again in place. This covers steps without secrets, flake evaluations
and flake checks. Connection failures, timeouts, HTTP 429 and HTTP 5xx count. Other HTTP errors and
any other error in the output don't.

- The waits are 5, 10, 20 and 40 seconds, then one minute each, for at most 8 tries.
- No try starts later than 10 minutes after the first failure. The step's own timeout still applies
  to all tries together.
- The log says why each try failed and when the next one starts.
- A step with secrets isn't run again in place, because it may already have changed something. Only
  the fetch of its [flake inputs](#flake-inputs-of-a-deploy) is retried, with the same limits. A step
  with `safe_to_retry = false` isn't run again in place either.

A job that still fails ends as `worker_lost`. Its summary starts with `Network failure:`, its Check
Run is titled "network failure", and `get_run` in [MCP](mcp.md) returns `network_failure: true`.
Before it ends, the job gets its [automatic retries](#automatic-retries), and a step also the
attempts of its own setting. A commit that `git` can't fetch gets the same mark, but has its own
retries. A fetch that fails inside a Nix build, like a crate or a source tarball, isn't recognised
and isn't tried again in place, but its [cause](ci-insights.md#why-jobs-failed) can still be
`network`, and then the job is retried.

### Kubernetes priority for fuzz and mutation runs

With `--batch-backend k8s`, the worker creates Jobs in `--batch-namespace` and selects the node
with `--batch-node-name`. Use `--batch-priority-class <name>` to set `priorityClassName` on every
fuzz and mutation pod. The name must be a DNS subdomain and refer to an existing PriorityClass.
Without the flag the worker leaves the field out, so Kubernetes assigns the default priority.

Choose a class whose value is no higher than the deploy worker's (`ci-runner-low` in the example
below). Otherwise, when the node is full, Kubernetes can evict the deploy worker to make room for
a batch pod and interrupt a deploy. A class with `preemptionPolicy: Never` lets batch pods wait
without evicting any running pods.

If a pod stays `Pending` and the scheduler reports `Unschedulable` continuously for two minutes,
the worker cancels the Job and reports that the run never started. The failure includes the
scheduler's reason, such as `Insufficient cpu`. It counts as neither a crash nor a finding.

### Status of fuzz and mutation runs

While a fuzz or mutation run is active, the worker keeps asking Kubernetes or Podman for its state.
A timeout, a refused or dropped connection, HTTP 429 or HTTP 5xx doesn't end the job, because the
run itself may be fine.

- The worker asks again after 1, 2, 4, 8 and 16 seconds, then after 30 seconds each time, until 5
  minutes after the first failure. The run's deadline, a cancellation and a lost lease still apply.
- The job's log says when the status can't be read and when it can be read again. Output from the
  run in between arrives after that.
- If the status still can't be read after 5 minutes, the job ends as `worker_lost` with the last
  error.
- If the run was still waiting to start, its time to start begins again once the status can be read,
  because the worker can't tell what happened in between.
- Any other error, like a missing job, a refused permission or an invalid answer, ends the job at
  once.

Two other requests are repeated with the same waits and the same 5 minutes:

- **Creating the Kubernetes Job.** Its name comes from the garimpo job and its lease, so a repeat
  can't start a second run. If an earlier request did create it, the worker goes on with that run.
  A Podman container isn't created again, because Podman may have made it without starting it.
- **Stopping a run at its time limit.** The results that a mutation run has so far are kept once the
  stop is answered. After a cancellation, a shutdown, a pause or a lost lease, the worker asks once.

### Measure how often deploys need the network

Count one night's deploys in the deploy worker's logs. Each deploy with a `flake.lock` logs one
`got a deploy's flake inputs` event, with the fields `locked`, `in_store`, `from_garimpo`,
`from_binary_cache`, `from_source` and `missing`:

- Deploys that fetched from github.com or another source: `from_source` or `missing` above 0.
- Deploys that failed on the network, from the database:

```sql
SELECT count(*) FILTER (WHERE network_failure) AS network_failures, count(*) AS deploys
FROM jobs
WHERE spec_json ? 'secrets' AND finished_at >= now() - interval '12 hours';
```

## Steps with secrets

Steps that list `secrets` in `ci.toml` run only on a deploy worker, and a deploy worker runs nothing
else. The worker label `deploy` is reserved for this. The server decides from the step and its run,
not from the labels a job asks for, because a pull request can change those:

- A step with secrets goes only to a worker with the label `deploy`.
- A deploy worker gets only such steps, and only when the run may receive every secret that the step
  lists. The run must be for a branch or tag that each secret's pattern matches, and never for a
  pull request.
- A deploy worker never gets a Nix evaluation, a flake check, fuzzing or mutation testing.
- A step that asks for the label `deploy` and lists no secrets never starts.

While no deploy worker is free, the step stays queued. The run page and the Check Runs say that it
waits for a deploy worker. If the run may not receive a listed secret, the server fails the step
without giving it to a worker, and its summary names the reason. Other workers lease everything
else as before.

### Start a deploy worker

Pass `--label deploy` each time the worker starts, not only when it pairs. The worker checks every
lease again. If a lease isn't a step with secrets from a trusted run, the worker releases it and
exits with an error. Also give the worker the labels that your projects require, such as their
`default_labels`, because a step still needs all of those.

No pull request may write to the Nix store that a deploy builds from:

- Give the worker its own user, state directory, and Nix store and daemon. Don't share them with a
  worker that runs other jobs.
- Don't add a Garimpo cache to its `nix.conf`. The NixOS and nix-darwin modules reject `caches`
  together with the label `deploy`. The server sends a deploy no cache to read from and refuses
  uploads from it, and the worker sets `substituters` to `https://cache.nixos.org/` alone. Only
  [flake inputs](#flake-inputs-of-a-deploy) come from Garimpo. Anything else that the step needs is
  built from the commit.

Artifacts that a deploy fetches from a step in its `needs` come from an ordinary worker. Build in the
deploy step whatever it must be able to trust.

Upgrade the server before you start its first deploy worker, because an older server sends that worker
any job. Steps with secrets wait until the deploy worker is online.

### Deploys that replace their own worker

A deploy can install a new version of the worker that runs it. The old worker may only get its stop
signal minutes later, and would cut off the next deploy. To prevent that, create the file that
`$GARIMPO_REPLACES_WORKER` names, just before the change that replaces the worker:

```sh
touch "$GARIMPO_REPLACES_WORKER"
```

When the step ends, also if it fails or is cancelled, the worker takes no new job. Waiting deploys
stay queued, and the new worker runs them.

- The Machines page shows the worker as paused, with the step that replaces it. The step's log says
  so too.
- If nothing stops the old worker within 15 minutes, it takes jobs again and logs
  `no new worker replaced this one; taking jobs again`.
- If the old worker stopped and the new one doesn't start, the run page and the Check Runs say that
  the step waits for a deploy worker, and the Machines page shows the worker as offline.
- Only a deploy worker sets the variable, and not for a prepare command. Older workers don't set it,
  so check that it isn't empty. The name is reserved, so `ci.toml` can't use it as a step `env` key or
  a secret name.
- Give such a worker one slot (`--max-concurrency 1`). The deploys in its other slots would still be
  cut off.
- The worker can't know about a replacement that no step announces, such as a change to its manifest
  by hand. Pause it on the Machines page and let its job end first.

### Prepare a deploy while the checks run

A deploy worker is idle until the checks of a push pass. Name a prepare command to use that time:

```toml
[[steps]]
name = "deploy"
secrets = ["DEPLOY_TOKEN"]
command = ["nix", "run", ".#deploy"]
env = { GARIMPO_PREPARE = "nix build --no-link --print-build-logs .#deploy" }
```

For a push to the default branch, the deploy worker runs it once the evaluation has planned the
run's steps. The step finds the result in the worker's Nix store. The command should only build,
because the checks may still fail.

- It is split at spaces and runs without a shell, so quotes, `$`, `|` and similar characters make
  `ci.toml` invalid. So does `GARIMPO_PREPARE` on a step without secrets.
- It has the step's `env`, `sandbox` and `timeout_secs`, but no secrets and no artifacts.
- A ready deploy goes first. If it is another one, the worker stops the command and starts it again
  after that deploy. If it is the command's own deploy, the worker lets the command finish.
- The worker stops the command if a check fails, the run is cancelled, a newer commit replaces the
  step, or you pause or drain the worker.
- If the command fails, the run goes on and the step builds everything itself.

The step's log starts with the last 256 KiB of the command's output and a line that says how it
went. While the command runs, only the deploy worker's own log shows it.

A prepare command runs code from the default branch before its checks pass. Read [what that
means](security-policy.md#prepare-commands) first. The design is in
[012-prepare-commands.md](design/012-prepare-commands.md).

Upgrade the server, the deploy worker and the workers that evaluate, in any order. Until all three
are new, the command doesn't run.

### Flake inputs of a deploy

A deploy doesn't need github.com for the flake inputs that CI already fetched for the same commit:

1. After the evaluation of a push that may [publish to the cache](#binary-cache-uploads), if any step
   in `ci.toml` lists secrets, the worker uploads the inputs in `flake.lock` to the project's cache.
2. Before a step with secrets, the deploy worker works out each input's store path from its
   `narHash` in the checked-out `flake.lock`. It asks the server for the paths that its store lacks,
   over the same gRPC connection as its leases.
3. It imports them with signatures required and no trusted key, so Nix accepts a path only if its
   content has the hash in `flake.lock`.
4. It looks for the rest on `cache.nixos.org`, then fetches what is still missing from its source
   with [retries](#network-failures). If that fails too, the step still starts, and Nix tries again.

The download from garimpo, the import and the lookup on `cache.nixos.org` each stop after 5 minutes
and leave the remaining inputs to the next source. An input that garimpo can't send doesn't stop the
others.

Only the bytes of an input cross over from CI. The server answers only the worker that runs the
deploy, and only for a path that is content-addressed and has no references. It never sends a build
output. The deploy worker writes the path's name, hash and metadata itself, from the commit. A CI
worker or a cache that changes an input can therefore make Nix refuse it, but can't make a deploy use
it. A deploy step itself gets no access to the cache.

The log of each deploy says where its inputs came from:

```text
flake inputs: 9 locked, 7 already in the store, 2 from garimpo, 0 from a public binary cache, 0 from their source, 0 not fetched
```

A project without a cache, or a branch that may not publish, gets its inputs from their source.

### Isolation between steps

The server sends a job only the secrets that its step lists. The worker checks that, and that the
run isn't a pull request, before the step starts. Two deploys can still share a deploy worker, and
each step runs as the worker's user. The worker keeps them apart in time:

- A step with secrets runs alone. Its job fetches the commit, then waits for the worker's other
  jobs to end. The worker leases nothing new until that job is over. A batch job in a Kubernetes
  pod doesn't count, because it runs outside the worker's container.
- A [prepare command](#prepare-a-deploy-while-the-checks-run) also runs alone, and all of this list
  applies to it. It ends before the job of a step with secrets fetches anything.
- Before the step, the worker kills every process that earlier jobs left. This also ends the
  `nix-store` sessions that hold temporary GC roots. If garbage collection then removes a
  derivation, its build starts from the checkout instead.
- The step gets a fresh checkout and its own cache directory, which no other job could write to.
- After the step, the worker kills what it left and deletes its scratch directory, including
  `HOME` and `TMPDIR`, before another job starts. If a process survives, the worker stops.
- Other processes of the same user can't read the worker's memory or environment.

A deploy can therefore wait for the deploys before it. Finding leftover processes needs Linux. A
macOS worker fails a step with secrets instead of running it.

This doesn't protect files that steps share with the worker. A step with secrets can still:

- Read the worker's `credential` file and lease steps, with their secrets, as that worker.
- Change the Nix store if the daemon trusts the worker's user or builds without a sandbox.
- Leave files in a shared `/tmp`, or in the worker's state directory above the checkout, where
  some tools look for configuration. Cargo reads `.cargo/config.toml` there.

Only code on a branch or tag that a secret's pattern matches can do this, so protect those branches
and tags. Use a deploy worker for each project if the projects don't trust each other.

## Dedicated evaluation and cached-build lanes

When the server advertises `dedicated_lanes` in its heartbeat response, each non-deploy worker
runs two small non-building lanes alongside its `--max-concurrency` CI build slots and optional
batch lane:

- **Evaluation lane (`nix_eval`, concurrency 1):** leases `nix_eval` jobs even while all CI build
  slots are busy with long builds, bounded by `--memory-ceiling-mib` (default 8,192 MiB) and the
  per-priority Nix root limits below.
- **Cached-build lane (`cached_build`, concurrency 2):** leases `nix_build` jobs evaluated as
  `local` or `cached` (with `rebuild = false`) even while all CI build slots are busy. The worker
  verifies locally valid outputs via `nix-store --serve` (`QueryValidPaths`, locking enabled,
  substitution disabled) without spawning `nix build`, and fetches remote cache hits only after a
  `nix build --dry-run --no-link --max-jobs 0` pre-flight check confirms zero derivations to build
  and a missing closure within 256 paths, 256 MiB download, and 1 GiB unpacked. If substitution is
  unavailable, fails, or exceeds those bounds, the worker releases the lease with
  `refund_attempt = true` and `require_build_slot = true` so the job runs once in a regular build
  slot. Machine-origin checks and default-branch cache uploads still run on every cached hit.

Deploy workers (`--label deploy`) never poll the evaluation or cached-build lanes. Older workers
that omit the lane field in `LeaseJobRequest` keep leasing all supported CI kinds into their
`--max-concurrency` slots during rolling upgrades, and newer workers fall back to the same
behavior against an older server.

## Whose code a worker accepts

Each worker has a rule for whose code it runs. A newly paired worker accepts **nothing** until you
set the rule, on its pairing token or later:

```sh
garimpo admin pairing-token create --machine desktop --accept person-pushed
garimpo admin worker update --machine desktop --accept person-pushed
garimpo admin worker update --machine desktop --accept-project elo --accept-project lune
```

- `--accept any-run`: every run that garimpo runs.
- `--accept person-pushed`: only commits that a person pushed, never one that a bot pushed or
  whose pusher garimpo did not see. The exception is a
  [held run](gitops-runbook.md#hold-bot-pull-requests) that a person started: they vouch for it.
- `--accept-project <slug>`: every run of the named projects, whoever pushed it.
- `--accept nothing`: no job at all.

The rule covers every lane, including fuzzing and mutation, and applies from the next lease. A
refused job waits for another worker and says why on its run page. `/machines` shows and changes the
same rule. See [008-placement.md](design/008-placement.md#2-whose-code-a-worker-accepts) for how the
pusher is known and what happens on the default branch.

When several workers can take a job, it goes to the one with the most headroom left. A worker can
wait up to 15 seconds for a better one
([how the score works](design/008-placement.md#3-the-score)).

## Budget-based build leasing

By default, a worker leases build-lane jobs up to `--max-concurrency` fixed slots, as long as their
[measured cores](#cores-reserved-on-each-worker) fit the worker. An operator can
switch any non-deploy worker to budget-based leasing so small builds run alongside long builds
within a CPU and memory budget bounded by fresh live headroom (see
[008-placement.md](design/008-placement.md#step-2-530--implemented-budget-based-leasing-on-one-worker)):

```sh
garimpo admin worker update --machine homelab-2 \
  --budget-cores-millicores 12000 \
  --budget-memory-mib 12288 \
  --budget-max-jobs 8 \
  --budget-memory-floor-mib 2048
```

To switch immediately back to fixed slots without a release or restart (keeping the saved budget so
`--budget` can re-enable it, or `--clear-budget` to remove it):

```sh
garimpo admin worker update --machine homelab-2 --fixed-slots
```

The `/machines` page also shows each worker's configured budget. Its **Edit** form switches between
fixed slots and budget leasing, changes the budget, and clears it. For freshly paired workers,
`garimpo-worker run` accepts `--budget-cores-millicores`, `--budget-memory-mib`, `--budget-max-jobs`
(default `8`, max `32`), and `--budget-memory-floor-mib` (default `2048`). In budget mode, the
server adjusts the worker's active build-lane concurrency via `HeartbeatResponse` and passes
per-build `--cores` in each lease; deploy workers, older workers, and workers with stale or unknown
headroom stay on fixed slots.

### Cores reserved on each worker

Each build reserves the cores that it used in its last runs on the default branch. When the next build
in line needs more cores than are left, it waits until one ends. A worker with a budget reserves out of
the budget. One with fixed slots reserves out of the cores that it reports, which with
`--nix-daemon-observer` is the CPU limit of the Nix daemon's pod
([the rules](design/008-placement.md#step-8-740--implemented-cores-reserved-on-fixed-slots)).

This shows the average number of reserved cores in each hour of the last 3 days, next to the cores that
the worker has now:

```sql
WITH hours AS (
  SELECT h AS start, h + interval '1 hour' AS stop
  FROM generate_series(
    date_trunc('hour', now() - interval '3 days'),
    date_trunc('hour', now()) - interval '1 hour',
    interval '1 hour'
  ) AS h
)
SELECT
  hours.start AS hour,
  w.name AS worker,
  round(coalesce(sum(
    j.reserved_cores_millicores / 1000.0 * extract(
      epoch FROM least(coalesce(j.finished_at, now()), hours.stop)
        - greatest(j.started_at, hours.start)
    ) / 3600
  ), 0), 1) AS reserved_cores,
  CASE
    WHEN w.budget_leasing_enabled THEN round(w.budget_cores_millicores / 1000.0, 1)
    ELSE w.cpu_cores
  END AS available_cores
FROM hours
CROSS JOIN workers AS w
LEFT JOIN jobs AS j
  ON j.worker_id = w.id
  AND j.reserved_cores_millicores IS NOT NULL
  AND j.started_at < hours.stop
  AND coalesce(j.finished_at, now()) > hours.start
WHERE w.revoked_at IS NULL AND NOT 'deploy' = ANY (w.labels)
GROUP BY hours.start, w.id
ORDER BY worker, hour;
```

A worker with fixed slots can go above its cores for a while: evaluations never wait, and a build that
is larger than the worker runs when no other build does.

### Size a budget for a shared node

A budget counts only the expected size of the builds. What they read and write also takes page cache,
which no request reserves. If builds evict the page cache of other pods, those pods read from the
disk again and the node can stall. So set two things.

**1. The limit.** Tell the worker the largest budget that its node can spare:

```sh
garimpo-worker run … \
  --budget-limit-cores-millicores 8705 \
  --budget-limit-memory-mib 9391
```

Garimpo then refuses a larger budget, in the CLI and over gRPC. If a new limit is below the budget in
use, the worker goes back to fixed slots and keeps the budget as saved. `/machines`,
`garimpo admin worker list` and MCP `list_workers` show the limit. Without these flags, garimpo only
refuses a budget with more memory than the machine has.

`kubectl describe node <node>` shows `Allocatable`, and each pod's requests under
`Non-terminated Pods`. For CPU and memory:

> limit = allocatable − requests of the pods that run no builds − requests of pods that come and go

- Leave out the pods that do run the builds: the worker and the Nix daemon it uses.
- Count the pods that come and go at their largest: CronJobs, CI runners and batch jobs.
- Do it again when you add a pod to the node or raise a request.

**2. The budget.** It must fit the limit, and three more lines:

- **Measured use:** machine memory − p95 of what everything except builds uses − 4096 MiB. Requests
  can be lower than real use, and then the limit alone is too large.
- **The daemon:** the memory limit of the Nix daemon − the budget's memory floor. All builds run
  inside it, also those of other workers. garimpo keeps the builds of this worker within
  [the daemon's limit](#the-memory-limit-of-the-nix-daemon) by itself.
- **Unknown builds:** budget ÷ `--max-concurrency` is what a build without measurements counts as.
  It should be close to your largest build.

Take the smallest. Watch the node for a day before you raise it.

### The memory limit of the Nix daemon

With `--nix-daemon-observer`, the worker reports the memory limit of the pod that runs its Nix daemon.
garimpo keeps 1 GiB of it for the daemon, or a quarter of a limit below 4 GiB, and leases build jobs
only while their expected memory fits in the rest. This also applies to fixed slots. A job that is
larger than the rest goes to another worker or waits for one.

The worker needs no setting for this, but the observer must know the limit: pass it to
`observe-nix-daemon` with `--daemon-memory-limit-bytes`, for example from the Kubernetes Downward API,
or point `--daemon-cgroup` at the daemon's cgroup. Without either, garimpo has no limit to keep to.
`garimpo admin worker list` shows both numbers.

If the kernel kills the daemon anyway, the job's summary says so with the worker and the limit.
[The design](design/008-placement.md#step-7-723--implemented-the-memory-of-the-nix-daemon) has the
details.

### The node's memory and pressure

While a worker leases by budget, it reads the node's `/proc/meminfo` and `/proc/pressure` every 5
seconds. A pod sees the values of the whole node there, so this needs no permission and no observer.
The CPU signal counts the builds too; on a workstation it leaves them out.

| Signal | No new job from | Gives a job back from | Clear |
| --- | --- | --- | --- |
| `memory-available-mib` | 4096, or the floor + 2048 | 2048, or the floor | above 5/4 of the first limit |
| `memory-stall-percent` | 5 | 10 | below 4 |
| `io-stall-percent` | 20 | 40 | below 16 |
| `cpu-stall-percent` (Linux) | 50 | 80 | below 40 |
| `load-percent` (macOS) | 150 | 250 | below 120 |

- For memory, the larger value counts, so new jobs always stop before the budget's memory floor.
- The hold covers every lane, not only builds. `/machines` shows it as the worker's gate, with its
  reason and its current value. Each signal has a hold of its own, which ends after the signal was
  clear for 1 minute. Jobs start again when no hold is left.
- After two checks in a row at the second limit, the worker gives one job back, the cheapest to redo.
  It looks again after 20 seconds
  ([order and retries](design/008-placement.md#2-steps-under-pressure)).
- `--pressure <signal>=<hold>:<shed>` changes a limit and can be repeated.
- If the worker can't read one of the signals when it starts, it logs that and stays on fixed slots.
  If one goes missing later, it takes no new job until the signal is back.
- With fixed slots, none of this applies.

### Budgets of a workstation

On a machine that its owner also works on, `--present-budget-cores-millicores` and
`--present-budget-memory-mib` add a second budget for when they are there (both `0` for no jobs), and
`--budget-*` applies while they are away. The worker reports which one applies, so an operator can't
edit them. More flags:

- `--present-budget-max-jobs <n>`: defaults to `--budget-max-jobs`.
- `--pressure <signal>=<hold>:<shed>`: as [above](#the-nodes-memory-and-pressure), plus
  `disk-used-percent`, for the fuller disk of `/nix/store` and the state directory. That hold ends at
  the first check below its limit minus 2. A workstation's limits always apply, also with fixed slots,
  and its memory limits don't follow the floor.
- `--owner-active-cmd <path>`: exit `0` when the owner is there, `1` when away.
- `--pause-file <path>`: while it exists, the worker stops every job and takes none. A Unix time in
  it ends the pause.

[008-placement.md](design/008-placement.md#step-4-532--implemented-workstations) has the limits and
the order in which jobs are shed.

## Garbage collection during CI

Put `nix-store` on the worker's PATH alongside `nix` and `nix-eval-jobs`. The worker
starts `nix-store --serve --write` with the same store settings as the evaluator.
For each derivation and output it sends `QueryValidPaths` with locking enabled and
substitution disabled. Nix registers a temporary root even for an output that has
yet to be built. A missing derivation triggers one fresh evaluation.

In a distributed run, the evaluating worker keeps the connection open until a
heartbeat confirms that all Nix builds in the run have finished. Upgrade the server
first so it can send release instructions and handle attempt-preserving lease
releases. An older server ignores the request and the worker keeps those roots until
it exits. Each worker bounds retained and reserved sessions at 64, sharing them across
priorities (`low` while under 16, `normal` while under 48, `high` while under 64). A pull
request that its project raised to `high` has the limit of `normal`. At
64 sessions, the worker stops advertising evaluation capacity until a session is
released; it can still build jobs. If an evaluation finds no free root for its run's
priority, it releases its lease back to the queue without consuming an attempt. Each
build worker protects the derivation and known outputs through cache upload, including
when it must build from the checkout because the derivation is missing.

The publish job uses Python 3 and the same Nix protocol. It builds and roots the
publisher and archives before pushing. The publisher inherits the pipe to
`nix-store` across exec. Closing the pipe releases the roots, including on a crash.

To test on Linux with user namespaces enabled, run these commands in the dev shell.

```sh
cargo build -p garimpo-worker
bash scripts/test-nix-gc.sh
```

The test mounts a disposable Nix store and gives its daemon a separate PID namespace
and a private `/tmp`. It runs garbage collection during a local image publish and
between evaluation and build, then checks cleanup after normal exit and SIGKILL.
It also exercises single-user Nix.

## Container image (`.#workerImage`)

The Linux OCI image (`packages.<system>.workerImage`, built in `nix/worker-image.nix`) is designed to run over a host- or daemon-mounted `/nix/store` with a read-only root filesystem.

### Design

Every file shipped by the image lives outside `/nix/store` (`includeStorePaths = false`), so bind-mounting a shared `/nix/store` over `/nix/store` never hides the worker or its dependencies:

- `/usr/bin/garimpo-worker` — statically linked musl binary (`<arch>-unknown-linux-musl`, `-C target-feature=+crt-static`), default `Entrypoint`.
- `/usr/bin/git` and `/usr/libexec/git-core/git-remote-http` (plus relative symlinks `git-remote-https -> git-remote-http` and `git-upload-pack -> ../../bin/git`) — statically linked musl `git` built with `RUNTIME_PREFIX=YesPlease` against static `curlMinimal` + OpenSSL, so `git` resolves `libexec/git-core` and `share/git-core/templates` relative to `/usr/bin/git` with no `/nix/store` references.
- `/etc/ssl/certs/ca-bundle.crt` (regular file, plus symlink `ca-certificates.crt -> ca-bundle.crt`) — Mozilla CA bundle copied into the image rather than symlinked into `/nix/store`.
- `/etc/nix/nix.conf` — regular file setting `experimental-features = nix-command flakes`, because `garimpo-worker` clears child job environments (`ScrubbedEnv`) and does not forward the host’s `NIX_CONFIG`.
- Default `User`: `65532:65532` (non-root). Deployments override this when the Nix daemon's `allowed-users` requires a specific UID (such as `1001` on `homelab-2`).
- Default `Env`:
  - `HOME=/var/lib/garimpo-worker`
  - `PATH=/nix/var/nix/profiles/default/bin:/usr/bin:/bin`
  - `SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt`
  - `NIX_SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt`
  - `GIT_SSL_CAINFO=/etc/ssl/certs/ca-bundle.crt`
  - `RUST_LOG=info`
  - `SERVICE_VERSION=<git rev>`

The `nix` client binary itself is not baked into the image; it comes from the shared Nix daemon's `/nix/var/nix/profiles/default/bin` mounted alongside `/nix/store` (read-only), matching the daemon's Nix protocol version.

`checks.<system>.server.workerImage` enforces an exact allowlist of image files and required directories (including `/tmp` mode `1777`), verifies that all shipped binaries are valid statically linked ELF executables (no `PT_INTERP` or `DT_NEEDED`), checks that zero `/nix/store/...` entries or absolute/escaping symlinks exist, verifies that `garimpo-worker` probes `nix --version` with a UID-owned `HOME` even when `HOME` is unset, smoke-tests relocated `git` fetch/checkout and `git-remote-https` dispatch, and negatively tests that injecting `/nix/store/...` paths, extra binaries, non-ELF scripts, or absolute/escaping symlinks fails verification.

## Kubernetes pod shape (`homelab-2`)

Example Deployment for `lorenzolfm/homelab#562` running over the shared `github-runner-nix-daemon` store on `homelab-2`.

Prerequisites on `homelab-2`:

- Pre-create the persistent state directory owned by UID/GID `1001` (`runner`) so restarts keep the paired worker credential (`0600`):
  ```bash
  sudo install -d -o 1001 -g 1001 -m 700 /mnt/data/garimpo-worker
  ```
- Seal a pairing token into Secret `garimpo-worker-pairing` (key `pairing-token`). For private repositories without per-job clone tokens, pass `--github-token-file /secrets/github-token` as well.
- Ensure `netpol.yaml` denies all ingress and allows egress only to DNS, `garimpo:50051`,
  the configured cache listener, and public `:443` (GitHub and `cache.nixos.org`).

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: garimpo-worker
  namespace: default
  labels:
    app: garimpo-worker
  annotations:
    ignore-check.kube-linter.io/no-readiness-probe: "outbound gRPC poller with no listening port"
    ignore-check.kube-linter.io/no-liveness-probe: "a probe restart would abandon an in-flight CI job"
    probe-exempt.homelab/no-readiness-probe: "worker"
    probe-exempt.homelab/no-liveness-probe: "worker"
spec:
  replicas: 1
  strategy:
    type: Recreate
  selector:
    matchLabels:
      app: garimpo-worker
  template:
    metadata:
      labels:
        app: garimpo-worker
    spec:
      nodeSelector:
        kubernetes.io/hostname: homelab-2
      priorityClassName: ci-runner-low
      automountServiceAccountToken: false
      enableServiceLinks: false
      imagePullSecrets:
        - name: ghcr-pull
      terminationGracePeriodSeconds: 60
      # Override the image default (65532:65532) to 1001 (runner) because
      # github-runner-nix-daemon sets `allowed-users = root runner`.
      securityContext:
        runAsNonRoot: true
        runAsUser: 1001
        runAsGroup: 1001
        fsGroup: 1001
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: garimpo-worker
          # Pin both tag and digest once published (#24).
          image: ghcr.io/lorenzolfm/garimpo-worker:sha-REPLACE_ME@sha256:REPLACE_ME
          args:
            - run
            - --server
            - http://garimpo:50051
            - --name
            - homelab-2
            - --state-dir
            - /var/lib/garimpo-worker
            - --token-file
            - /secrets/pairing-token
            - --max-concurrency
            - "2"
            - --label
            - homelab-2
          securityContext:
            runAsNonRoot: true
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: ["ALL"]
          env:
            # Reuse github-runner-nix-daemon's warm store. Because the daemon
            # runs with `sandbox = false`, the trust boundary is garimpo's
            # webhook gate (trusted senders only, no fork heads).
            - name: NIX_REMOTE
              value: daemon
          resources:
            requests:
              cpu: 250m
              memory: 512Mi
              ephemeral-storage: 1Gi
            limits:
              cpu: "6"
              memory: 4Gi
              ephemeral-storage: 16Gi
          volumeMounts:
            - name: pairing
              mountPath: /secrets
              readOnly: true
            - name: state
              mountPath: /var/lib/garimpo-worker
            - name: tmp
              mountPath: /tmp
            - name: nix
              mountPath: /nix/store
              subPath: store
              readOnly: true
            - name: nix
              mountPath: /nix/var/nix/profiles
              subPath: var/nix/profiles
              readOnly: true
            - name: nix
              mountPath: /nix/var/nix/daemon-socket
              subPath: var/nix/daemon-socket
      volumes:
        - name: pairing
          secret:
            secretName: garimpo-worker-pairing
            defaultMode: 0440
        - name: state
          hostPath:
            path: /mnt/data/garimpo-worker
            type: Directory
        - name: tmp
          emptyDir:
            medium: Memory
            sizeLimit: 64Mi
        - name: nix
          persistentVolumeClaim:
            claimName: github-runner-nix
```

## Verifying the image locally against a host Nix daemon

Build and load the image:

```bash
nix build --no-update-lock-file .#workerImage
docker load < result
```

Verify that `garimpo-worker` and `git ls-remote` work over an empty `/nix/store` with a read-only root filesystem:

```bash
empty_store="$(mktemp -d)"
docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  -v "$empty_store:/nix/store:ro" \
  garimpo-worker:local --version

# lorenzolfm/garimpo is public and needs no token. To check access to a private repository, use its
# URL and pass a token via GIT_CONFIG_* just as garimpo-worker does:
basic="$(printf 'x-access-token:%s' "$(gh auth token)" | base64 -w0)"
docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  -e GIT_TERMINAL_PROMPT=0 \
  -e GIT_CONFIG_COUNT=1 \
  -e GIT_CONFIG_KEY_0="http.https://github.com/.extraheader" \
  -e "GIT_CONFIG_VALUE_0=AUTHORIZATION: basic $basic" \
  -v "$empty_store:/nix/store:ro" \
  --entrypoint /usr/bin/git \
  garimpo-worker:local ls-remote https://github.com/lorenzolfm/garimpo HEAD
rm -rf "$empty_store"
```

Verify `git` checkout + `nix flake check` through the host Nix daemon (matching the homelab-2 mount layout):

```bash
nix_pkg="$(dirname "$(dirname "$(readlink -f "$(command -v nix)")")")"
work="$(mktemp -d)"
mkdir -p "$work/profiles" "$work/home" "$work/cache" "$work/tmp"
ln -s "$nix_pkg" "$work/profiles/default"

sha="$(git rev-parse origin/main)"
basic="$(printf 'x-access-token:%s' "$(gh auth token)" | base64 -w0)"

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e HOME=/var/lib/garimpo-worker/home \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -e GIT_TERMINAL_PROMPT=0 \
  -v /nix/store:/nix/store:ro \
  -v "$work:/var/lib/garimpo-worker:rw" \
  --entrypoint /usr/bin/git \
  garimpo-worker:local init --quiet /var/lib/garimpo-worker/src

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e HOME=/var/lib/garimpo-worker/home \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -e GIT_TERMINAL_PROMPT=0 \
  -e GIT_CONFIG_COUNT=1 \
  -e GIT_CONFIG_KEY_0="http.https://github.com/.extraheader" \
  -e "GIT_CONFIG_VALUE_0=AUTHORIZATION: basic $basic" \
  -v /nix/store:/nix/store:ro \
  -v "$work:/var/lib/garimpo-worker:rw" \
  -w /var/lib/garimpo-worker/src \
  --entrypoint /usr/bin/git \
  garimpo-worker:local fetch --no-tags --quiet https://github.com/lorenzolfm/garimpo.git "$sha"

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e HOME=/var/lib/garimpo-worker/home \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -e GIT_TERMINAL_PROMPT=0 \
  -v /nix/store:/nix/store:ro \
  -v "$work:/var/lib/garimpo-worker:rw" \
  -w /var/lib/garimpo-worker/src \
  --entrypoint /usr/bin/git \
  garimpo-worker:local checkout --quiet --detach "$sha"

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e NIX_REMOTE=daemon \
  -e HOME=/var/lib/garimpo-worker/home \
  -e XDG_CACHE_HOME=/var/lib/garimpo-worker/cache \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -v /nix/store:/nix/store:ro \
  -v "$work/profiles:/nix/var/nix/profiles:ro" \
  -v /nix/var/nix/daemon-socket:/nix/var/nix/daemon-socket:rw \
  -v "$work:/var/lib/garimpo-worker:rw" \
  -w /var/lib/garimpo-worker/src \
  --entrypoint /nix/var/nix/profiles/default/bin/nix \
  garimpo-worker:local flake check

chmod -R u+w "$work" && rm -rf "$work"
```

Note: Nix requires `$HOME` to be owned by the container's effective UID when `/etc/passwd` has no matching entry. `garimpo-worker` creates each job's `HOME` and `TMPDIR` inside `--state-dir` under its own UID automatically.

## NixOS and macOS hosts

Non-containerized machines use `nixosModules.garimpo-worker` (`nix/modules/nixos-worker.nix`) or `darwinModules.garimpo-worker` (`nix/modules/darwin-worker.nix`), which wire `pkgs.git`, Nix, cgroup/launchd QoS, and optional availability gates directly.
