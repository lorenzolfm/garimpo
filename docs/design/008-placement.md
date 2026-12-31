# Resource-Aware Placement and Live Headroom

This document specifies the design for placing jobs across all able workers by live
resources (issue #528) and tracks which parts exist after each step.

For lease priority, aging, dedicated lanes, Nix roots, and slot booking, see
[002-slots-and-runs.md](002-slots-and-runs.md).

## Problem

Garimpo originally placed jobs with fixed per-worker slot counts and first-come pull
leasing:

- **Fixed slots ignore job size and live load.** `ci-server` runs four builds at once
  whether they are 21-second lints or multi-gigabyte Rust builds. Four lints wait behind
  four long builds; raising fixed slots to six stalled the node on memory on 2026-12-19.
- **No worker headroom telemetry.** Workers reported static totals (`WorkerHardware`:
  total cores, total RAM, state-dir free disk), never free cores or available memory now.
- **First-come pull never compares workers.** A job went to whichever matching worker
  asked first, and projects pinned `default_labels = ["ci-server"]`, leaving faster
  workstations (such as the 32-thread / 60 GiB desktop) idle.
- **All-or-nothing workstation gates.** Workstations stopped every job on the first key
  press and ran nothing while the owner worked, even when mostly idle, while host Nix
  daemon builds ran outside the worker unit's `Nice` / memory limits.

Measured on 2026-12-21 after dedicated eval and cached-build lanes (#524): real builds and
steps in human runs waited 3.0 minutes at the median and 10.8 minutes at p90 for a
`ci-server` build slot.

## Design Principles

1. **Hard rules come first and are never traded for speed.** Architecture and OS,
   capabilities, required labels, deploy-worker isolation (#464), and each worker's rule
   for whose code it accepts are strict eligibility filters.
2. **Every job has a measured size.** Garimpo learns each job's peak memory and cores from
   its own past default-branch measurements on workers, with a safe default for unseen
   jobs. Nothing a pull request controls can lower a job's expected size.
3. **Every worker reports live headroom.** Heartbeats carry free cores, available memory,
   root and Nix store free disk, owner presence, and gate refusal state. Stale reports
   count as unknown, never as free.
4. **Budget-based concurrency replaces fixed slots.** A worker accepts jobs that fit its
   configured CPU/memory budget minus active expected sizes, bounded by live headroom.
5. **Best able worker at start time.** Ready jobs go to the able worker with the most
   headroom remaining after placing the job, plus a bounded store-warmth bonus and an
   owner-present penalty, decided when the job starts. A Nix build goes first to a worker that
   already built the same derivation.
6. **Personal machines back off in steps.** Workstations carry separate away and present
   budgets, stop taking new jobs before shedding the cheapest-to-redo job under pressure,
   and run Nix builds at low CPU/IO priority inside memory bounds.
7. **No work is lost.** Shed or lost jobs return to the queue and run on any able worker.
8. **Everything is visible.** Per worker: live headroom, headroom age, owner activity,
   and gate reason. Per job: measured attempt size, expected size, wait reason, and
   placement decision.

## Rollout Status

| Step | Issue | Scope | Status |
| --- | --- | --- | --- |
| 1 | #529 | Live worker headroom, per-attempt job sizing, expected size, visibility, metrics | **Implemented** |
| 1b | #536 | Cross-pod Nix daemon observer for headroom and build sizing (`ci-server`) | **Implemented** |
| 2 | #530 | Budget-based leasing on one worker, dynamic `--cores`, starvation bounds | **Implemented** |
| 3 | #531 | Cross-worker placement scoring, code-acceptance rules, project unpinning | **Implemented** |
| 4 | #532 | Two-budget workstations, stepped shedding, low-priority Nix builds | **Implemented** |
| 5 | #533 | Mutation runs on the desktop batch lane | **Implemented** |
| 6 | #609 | Budgets on shared nodes: memory, pressure and a limit per node | **Implemented** |
| 7 | #723 | The memory of the Nix daemon: no plan exceeds it, on fixed slots too | **Implemented** |
| 8 | #740 | Cores reserved from measured use on workers with fixed slots | **Implemented** |

After Steps 1, 1b, 2, and 3 (#529, #536, #530, #531), workers stay in fixed-slot mode until an operator
configures and enables a CPU/memory budget on that worker. Deploy workers, older workers, and
workers with stale or unknown headroom remain on fixed slots. Since Step 8 (#740), fixed slots also
[reserve cores](#step-8-740--implemented-cores-reserved-on-fixed-slots), except on deploy workers.

---

## Step 1 (#529 — Implemented): Live Headroom and Job Sizing

### 1. Worker Live Headroom

Workers attach an optional `WorkerHeadroomReport` to every `HeartbeatRequest` (every 10s).
An older worker that omits `headroom` continues to work; its headroom reads as unknown.

#### Memory Available (`memory_available_mib`)

- **Linux:** Takes the minimum (tightest bound) of:
  1. Host `MemAvailable` from `/proc/meminfo` (kernel reclaimable-aware available memory).
  2. The worker's own cgroup v2 effective available memory, walking ancestors from
     `/proc/self/cgroup` (`0::...`) up to `/sys/fs/cgroup` (bounded depth 32). At each
     ancestor with a finite `memory.max` or `memory.high`, effective limit is
     `min(memory.max, memory.high)` and working set is
     `memory.current - inactive_file` (from `memory.stat`, matching cAdvisor working set so
     reclaimable page cache does not falsely trigger zero headroom). Available is
     `limit - working_set`.
  3. The Nix daemon cgroup's effective available memory (checked at `--nix-daemon-cgroup`
     when set, or auto-probed at `/sys/fs/cgroup/system.slice/nix-daemon.service` when Nix
     is enabled).
  4. When `--nix-daemon-observer <socket>` is configured (Step 1b / #536), the remote Nix
     daemon pod's available memory reported by `garimpo-worker observe-nix-daemon`
     (`daemon_memory_limit - sum(Pss)` across the daemon and all its descendants, including
     non-Garimpo builds such as GitHub runner jobs, with `VmRSS` fallback or cgroup v2 when
     `--daemon-cgroup` is set). The daemon container's memory limit is supplied via the
     Kubernetes Downward API (`resourceFieldRef` targeting `nix-daemon`), requiring no host
     `/sys` or cgroup mounts. The worker also reports that pod's CPU limit as its number of cores
     ([Step 8](#2-how-many-cores-a-worker-has)).
  Reporting against the tightest limit ensures containerized workers such as `ci-server`
  (Kubernetes pod `resources.limits.memory` for both the worker and the Nix daemon pod) and
  cgroup-limited Nix daemons never report the host node's unreserved total as free.
- **macOS:** Reads `vm_stat` and computes
  `(Pages free + Pages inactive + Pages speculative) * page_size`, avoiding double-counting
  purgeable pages that overlap inactive pages.

#### CPU Cores Free (`cores_free_millicores`)

Reported in millicores (`1000` = 1.0 core), matching `BatchLaneCapacity` and `garimpo.toml`.

- **Linux:** Takes the minimum of host free millicores, worker cgroup free millicores, and
  Nix daemon cgroup free millicores:
  - *Host free cores:* Computed from the `/proc/stat` `(idle + iowait) / total` tick delta
    between heartbeats (`host_cores * 1000 * delta_idle / delta_total`). On the very first
    heartbeat before a delta exists, falls back to `/proc/loadavg` 1-minute load
    (`max(0, host_cores - load1)`). Unlike load average alone—which includes uninterruptible
    disk sleep (`D` state) and decays slowly—`/proc/stat` deltas reflect actual CPU
    headroom over the 10-second heartbeat window.
  - *Pressure Stall Information (PSI):* When `/proc/pressure/cpu` reports `some avg10 > 0`,
    host free millicores are scaled by `(100 - avg10) / 100` so scheduler contention
    conservatively discounts apparent idle gaps.
  - *Cgroup accounting:* When the worker cgroup or Nix daemon cgroup has a finite `cpu.max`
    (`quota / period`), free millicores equal
    `limit_millicores - (delta_usage_usec * 1000 / elapsed_usec)` from `cpu.stat`.
  - *Remote Nix daemon observer (`--nix-daemon-observer`):* When configured, also takes the
    minimum with the daemon pod's free millicores (`daemon_cpu_limit_millicores - used`,
    where `used` is computed over a 10-second sliding window of monotonic inclusive ticks
    across the daemon tree, counting GitHub runner builds as well). If the observer is
    absent, slow (> 500 ms), or invalid, the worker falls back to local bounds cleanly.
- **macOS:** Computes `max(0, host_cores - load1)` from `sysctl -n vm.loadavg`.

#### Disk Free, Owner Presence, and Gate Refusal

- **Disk free:** `statvfs("/")` (`root_disk_free_mib`) and `statvfs("/nix/store")`
  (`nix_store_disk_free_mib`, omitted if `/nix/store` does not exist).
- **Owner presence (`owner_active`):**
  1. If `--owner-active-cmd <path>` is configured, uses its exit status (`0` = active,
     `1` = away, other/timeout = unknown).
  2. Else if the availability gate is currently vetoed with `WorkerGateKind::Idle`, reports
     `true`.
  3. Else on Linux, reads `/run/systemd/seats/seat0` and the active session file in
     `/run/systemd/sessions/` (no subprocess): headless servers and containers without
     `seat0` report `false`; an active local user session (`STATE=active`, `CLASS=user`,
     `REMOTE=no`) reports `true`, otherwise `false`.
  4. On macOS, parses `HIDIdleTime` from `ioreg -c IOHIDSystem`: idle `< 300s` reports
     `true`, `>= 300s` reports `false`, unavailable reports unknown.
- **Gate refusal:** Already reported once via `WorkerGateState { kind, reason, since }`
  (#526 / #527) on `HeartbeatRequest`, `Worker`, MCP `list_workers`, and `/machines`.

#### Server Storage and Staleness Rule

The server stores `headroom_reported_at` using its own **database clock** (immune to worker
clock skew) alongside the five headroom columns on `workers`, constrained by
`workers_headroom_consistent` and `workers_timestamps_ordered`.

- **Staleness age (`WORKER_HEADROOM_MAX_AGE`):** **`30 seconds`** (three 10-second
  heartbeat intervals, below the 35-second `WORKER_OFFLINE_AFTER_DEFAULT` offline timeout).
- Any report older than 30 seconds—or any worker in `offline` status—resolves to
  `LiveWorkerHeadroom::Stale`: all resource values (`cores_free_millicores`,
  `memory_available_mib`, disk, `owner_active`) read as **unknown (`null`)**, never as
  free, while `reported_at`, `age_seconds`, and `stale: true` remain visible for diagnosis.
- Workers that are `revoked` (which clears `headroom_reported_at`) or have never sent
  headroom (such as older versions during a rolling upgrade) resolve to
  `LiveWorkerHeadroom::Unknown`.

### 2. Per-Job Attempt Resource Measurement

Each finished or retried non-infrastructure job attempt inserts a row into
`job_attempt_resources (job_id, attempt)` holding:

- `peak_memory_mib` (`positive_integer`, nullable, `1..=1_048_576`)
- `cpu_time_ms` (`positive_bigint`, nullable, `1..=5_529_600_000`)
- `cpu_cores_millicores` (`positive_integer`, nullable, `1..=256_000`; computed as
  `ceil(cpu_time_ms * 1000 / wall_time_ms)`)
- `wall_time_ms` (`positive_bigint`, nullable, `1..=172_800_000`; falls back to server
  `finished_at - started_at`)

Every measured column uses a strictly positive SQL domain (`>= 1`) and `NULL` for unknown,
making it impossible to record an unmeasured size as `0`.

#### Measuring Nix Builds (`nix-daemon`) and Error Bounds

Because `nix build` delegates compilation to `nix-daemon`, measuring only the `nix` CLI
client process would grossly under-report build size. The worker uses a three-tier
strategy:

1. **Tier 1 — Per-build cgroup v2 (`nix.settings.use-cgroups = true`, Linux):**
   `nixosModules.garimpo-worker` enables `nix.settings.use-cgroups` by default, with the
   `cgroups` experimental feature that `nix-daemon` needs to start with it (Nix 2.12 or
   later; still experimental in 2.36). See [machines.md](../machines.md#cgroups-for-nix-builds).
   While `nix build` runs, the worker locates the forked `nix-daemon <client-pid>` handler
   process (checking `nix-daemon`'s `cgroup.procs` first, then `/proc`), walks its
   descendants via `/proc/<pid>/task/*/children`, and follows any `nix-build-*` path from
   `/proc/<pid>/cgroup`. It reads kernel-maintained `memory.peak` (fallback
   `memory.current`) and `cpu.stat` `usage_usec`.
   - **Accuracy:** Exact to the kernel page (4 KiB) for peak memory and microsecond for CPU
     time (**< 1% error**, including brief spikes and short-lived compiler processes).
2. **Tier 2 — `nix-daemon` descendant tree sampling (Linux `use-cgroups = false` or
   macOS):**
   When no `nix-build-*` cgroup exists, the worker samples the descendant tree of the
   matched `nix-daemon <client-pid>` handler every 150 ms on Linux (via
   `/proc/<pid>/task/*/children`, reading `stat` and `status`) or every 500 ms on macOS
   (via `ps`). Peak memory takes `max(sum(VmRSS), max(VmHWM))`; CPU time combines live
   subtree `utime + stime + cutime + cstime` roll-up with tracked per-`(pid, starttime)`
   peaks.
   - **Accuracy:** Peak memory within **~5–10%** for workloads lasting >= 150 ms (500 ms on
     macOS); single-process spikes are exact via `VmHWM` on Linux, while multi-process
     spikes shorter than one sample tick can be under-counted. CPU time is within one
     sample tick (**<= 150 ms** Linux, **<= 500 ms** macOS; **< 2%** on builds >= 10 s).
3. **Tier 3 — Cross-pod Nix daemon observer (`--nix-daemon-observer <socket>`, Step 1b /
   #536, e.g. `ci-server`):**
   When the worker and `nix-daemon` run in separate Kubernetes pods (sibling PID
   namespaces), `SO_PEERCRED` reports client PID `0` to the daemon. Older handlers can
   appear as `nix-daemon 0`, so the worker cannot match by peer PID. A small
   read-only sidecar (`garimpo-worker observe-nix-daemon`, reusing the `garimpo-worker`
   image) runs beside `nix-daemon` in the daemon's pod (which already enables
   `shareProcessNamespace: true` as user 1001 with no added capabilities or host mounts):
   - Every 150 ms, the observer scans `/proc` for direct children of `nix-daemon` or
     `nix daemon`. On Nix 2.36 a handler can have `comm` equal to `exe` and run as
     `nix-daemon.worker-0 --stdio --force-trusted --log-format raw --process-ops`.
     The observer measures each handler's builder descendants (`VmRSS`/`VmHWM` and
     `utime + stime + cutime + cstime` with reaped-child roll-up from the handler's own
     `cutime + cstime`, excluding the idle handler's own RSS), and reads the derivation
     paths currently built by that handler from `/proc/<handler>/fd` build log targets
     (`.../drvs/<2>/<30>-<name>.drv(.bz2)?`, relying on Nix's default
     `keep-build-log = true`). Completed handlers stay in a bounded 5-minute buffer.
   - While `nix build --no-link --print-build-logs` runs, the worker captures validated
     top-level `building '/nix/store/....drv'...` and
     `checking outputs of '/nix/store/....drv'...` lines from stderr (rejecting
     `<drv>> `-prefixed builder output) and matches them against the observer's handler
     snapshots taken during the build window.
   - **Concurrent and shared derivations (lock-owner attribution):** Two builds running at
     once on the same daemon have separate handler processes and are measured independently.
     Each derivation is counted solely on the handler that acquired its output lock and
     actually built it (emitting `building '<drv>'`):
     - *Shared dependency:* counted on the job whose handler built the dependency; a
       concurrent job that waits on the lock records only the derivations its own handler
       built.
     - *Shared top-level derivation:* counted on the job whose handler built it; a
       concurrent waiter emits no `building` line and records unknown (`NULL`) for memory,
       CPU time, and cores rather than double-counting.
     - *GitHub runner builds:* counted in the daemon pod's headroom use, and never matched
       to a Garimpo job's size (even if both request the same derivation concurrently).
   - If a builder such as Postgres becomes a child of the pod's PID 1, prior samples
     still contribute to the job's peak and CPU totals. Later usage falls outside the
     handler tree and the daemon tree used for headroom. Cgroup headroom still includes
     that usage if the process stays in the measured cgroup.
   - The observer reports gaps on socket reads, including idle periods with no active
     handler and handlers without a build log. Only the worker knows which build it
     tried to match. It logs the reason when measurement fails. Both limit each reason
     to once per minute. After 10 seconds without snapshot progress (twice the maximum
     sample interval), the observer closes the socket without sending stale build or
     headroom data. The worker also discards measurements after 10 seconds without
     progress. It reports expired handlers separately when a fresh snapshot contains
     only handlers that finished before the build window.
   - Scans run on Tokio's blocking pool, one at a time, so a slow scan doesn't delay socket
     reads or shutdown signals. If a scan panics, the observer logs a warning, drops its
     handler history and scans again on the next tick. The last snapshot stays readable until
     it is 10 seconds old. If the first scan panics, there is no snapshot until one succeeds.
   - **Accuracy:** Matches Tier 2 on Linux — peak memory within **~5–10%** for workloads
     lasting >= 150 ms (exact to the page for single-process spikes via `VmHWM`); CPU time
     within one sample tick (**<= 150 ms**, **< 2%** on builds >= 10 s).
   - **Fail-open fallback:** When `--nix-daemon-observer` is unset, or the observer socket
     is missing, incompatible (version mismatch), stalled (> 500 ms), or returns malformed
     or out-of-bounds data, peak memory, CPU time, and cores are recorded as **unknown
     (`NULL`)** (never zero, never the tiny `nix` CLI client's RSS) and the job runs
     unaffected and undelayed.

Direct child jobs (`step` and `nix_eval`) run in the worker's own process group and are
always measured via `/proc/<pid>/task/*/children` (Linux) or `ps` (macOS) with the Tier 2
accuracy bounds above. Batch jobs (`fuzz` and `mutation`, executed via the batch runner)
record `wall_time_ms` from the server fallback until batch runner instrumentation lands in
Step 5.

#### Privacy and Confinement

No command lines, file paths, or environment variables ever leave the worker or are logged
by the measurer. `/proc/<pid>/cmdline` (and macOS `ps` `args`) is only matched in-memory
to identify daemon and handler PIDs, including the numbered Nix 2.36 worker command
above, and is immediately discarded.

The cross-pod observer (`observe-nix-daemon`) binds its Unix socket with mode `0600` by
default and is strictly read-only at the protocol level: it never reads input bytes from
clients, writes a bounded JSON snapshot containing only protocol version, monotonic
timestamps, resource numbers, and validated `/nix/store/<hash>-<name>.drv` derivation
paths, and closes the connection. No command lines, environment variables, PIDs, or build
logs leave the daemon pod. Because pull-request builds run as the same user under
`sandbox = false`, the worker validates and bounds every field from the observer, rejects
forged builder-prefixed stderr lines, and keeps Step 1's rule that a pull request can't lower an
expected size.

### 3. Expected Job Size Rule and Anti-Gaming

Every job has a computed expected size for its `(project_id, job_name, required_arch)` key:

- **Attempts included:** The most recent **`20`** (`EXPECTED_SIZE_WINDOW`) attempts in
  `job_attempt_resources` matching `(project_id, job_name, required_arch)` that satisfy all
  of:
  1. `outcome = 'succeeded'` (failed/aborted attempts can exit early with tiny memory and
     must never shrink expected size),
  2. `is_default_branch = true` (default-branch non-PR runs only),
  3. `from_cache = false` (cached `nix_build` hits never shrink real build estimates),
  4. `recorded_at >= now - 30 days` (`EXPECTED_SIZE_LOOKBACK_DAYS`).
- **Statistic:** Nearest-rank **p90** (`index = ceil(0.90 * n) - 1` on sorted ascending
  non-null samples), computed independently for `peak_memory_mib` and
  `cpu_cores_millicores`. For `n = 1`, p90 is that sample; for `n = 20`, it is the 18th
  largest value—providing a conservative safety envelope while tolerating isolated outliers.
- **Default for unseen jobs (or an unmeasured dimension):** **`2,048 MiB` memory** and
  **`2,000 millicores` (2.0 cores)** (`DEFAULT_EXPECTED_MEMORY_MIB`,
  `DEFAULT_EXPECTED_CORES_MILLICORES`), matching one current CI slot share
  (`CI_SLOT_MEMORY_MIB_DEFAULT`).
- **Floors:** the expected size is never below the newest default-branch attempt, nor below the p90
  of the *full builds* of the key, on the default branch and in pull requests. Without this, a
  build that compiled nothing would make a job look small
  ([Step 7](#3-a-build-that-compiled-nothing)).
- **Anti-gaming:** Sizes come strictly from OS/kernel measurement on the worker—never from
  `ci.toml`, flake outputs, or job logs. Pull-request runs (`is_default_branch = false`) only count
  for that floor, so they can raise an expected size but never lower it. Nothing a pull request
  controls can lower a job's expected size.

### 4. Measurement Overhead

- **Per heartbeat (every 10 s):**
  - Linux: ~6–10 procfs/sysfs/`statvfs` reads, zero subprocesses — **< 0.5 ms per
    heartbeat (< 0.005% CPU)**.
  - macOS: `vm_stat`, `sysctl -n vm.loadavg`, `ioreg -c IOHIDSystem`, and two `statvfs`
    calls — **~10 ms per heartbeat (~0.1% CPU)**.
- **Per running job:**
  - Linux: `O(job_processes)` via `/proc/<pid>/task/*/children` every 150 ms (~0.15 ms per
    tick, **< 0.1% of one core**; ~0.03 ms per tick when reading cgroups).
  - macOS: `ps` every 500 ms (~2–3 ms per tick, **~0.5% of one core**).
- **Cross-pod Nix daemon observer sidecar (`observe-nix-daemon`):**
  - Runs on a single-threaded Tokio runtime plus one blocking thread for scans
    (`2` threads): measured **~7.5 MiB VmRSS**
    (**~5.3 MiB PSS**, **~0.6 MiB private anonymous**) and **< 10 millicores** CPU
    (`16 MiB` / `10m` Kubernetes request, `64 MiB` / `100m` limit).
  - Worker polls the observer over Unix domain socket once per heartbeat and every 1 s
    during a Nix build (< 0.5 ms per read, 500 ms hard timeout).

### 5. Visibility and Bounded-Cardinality Metrics

- **MCP `list_workers` & `/machines`:** Show each worker's live headroom (free cores,
  available memory, root and Nix store free disk, owner activity), report age, stale/unknown
  status, and active gate refusal reason.
- **MCP `get_run` & `/runs/[id]`:** Show each job's measured attempt size (peak memory,
  CPU time, cores, wall time; unknown when unmeasured) alongside its expected size (memory,
  cores, sample count, and `measured` vs `default` source).
- **Metrics (bounded labels only):**
  - Worker headroom observable gauges (label `worker.name`, plus `disk.mount` in
    `{"root", "nix_store"}`; stale or unknown workers omit free-resource points so stale
    headroom never exports as free):
    `garimpo.worker.headroom.cores_free`, `garimpo.worker.headroom.memory_available`,
    `garimpo.worker.headroom.disk_free`, `garimpo.worker.headroom.owner_active`,
    `garimpo.worker.headroom.age`.
  - Job size histograms (labels `project.slug`, `job.kind`, `worker.arch`, `worker.name` —
    `check.name` is intentionally omitted because job names are chosen in pull requests):
    `garimpo.job.peak_memory`, `garimpo.job.cpu_time`, `garimpo.job.cpu_cores`.

---

## Step 2 (#530 — Implemented): Budget-Based Leasing on One Worker

### 1. Operator-Configured Worker Budget and Free-Capacity Formula

Each non-deploy worker can carry an operator-configured build-lane budget stored on `workers`:

- **`budget_cores_millicores`** (`1,000..=256,000` millicores),
- **`budget_memory_mib`** (`256..=16,777,216` MiB),
- **`budget_max_jobs`** (`1..=32`, default `8`): hard maximum concurrent build-lane jobs,
- **`budget_memory_floor_mib`** (`256..=16,777,216` MiB, default `2,048` MiB): live available
  memory floor below which the worker takes no new build job.

Budget leasing activates on the `build` lane only when **all** of the following hold:

1. `budget_leasing_enabled` is set and the worker is not a deploy worker (`deploy` label is
   rejected at the database constraint, handler, CLI, and worker levels).
2. The worker advertises `supports_budget_leasing = true` in `HeartbeatRequest` (older workers
   omit this field and continue using fixed slots unchanged).
3. The worker's live headroom is **fresh** (`<= 30s` old) and includes both
   `cores_free_millicores` and `memory_available_mib`. If headroom is unknown or stale, leasing
   falls back to fixed slots (`max_concurrency`, reduced by `blocked_ci_slots`), which still can't
   reserve more cores than the budget has (Step 8).

When a job is leased under budget mode, its resolved `(leased_expected_memory_mib,
leased_expected_cores_millicores)` is snapshotted on the `jobs` row (and cleared on requeue/rerun).
Free capacity for the next build job is:

- `budget_free_mem = budget_memory_mib - sum(active build expected memory)`
- `budget_free_cores = budget_cores_millicores - sum(active build expected cores)`
- `unobserved_mem`, `unobserved_cores`: sum over active build jobs not yet reflected in the last
  heartbeat (`started_at IS NULL` or `started_at >= headroom_reported_at`), preventing bursts
  between 10-second heartbeats from over-drawing live headroom without double-counting already
  running jobs
- `headroom_free_mem = live_memory_available_mib - budget_memory_floor_mib - unobserved_mem`
- `headroom_free_cores = live_cores_free_millicores - unobserved_cores`
- `free_mem = min(budget_free_mem, headroom_free_mem)`
- `free_cores = min(budget_free_cores, headroom_free_cores)`

### 2. Unseen Jobs Default to One Fixed-Slot Share

For any dimension (`memory` or `cores`) that has no measured default-branch baseline yet, budget
leasing resolves the unseen job to that worker's share of one fixed slot:

`slot_share = worker_default_slot_share(budget_dimension, max_concurrency)`

which is `floor(budget_dimension / max_concurrency)` (falling back to `ceil` only in tiny
degenerate budgets where `(max_concurrency + 1) * floor <= budget_dimension`). Thus, on any
configured budget, at most `max_concurrency` unseen jobs fit at once, so unknown jobs behave like
fixed slots.

### 3. Hard Bounds

Every bound is explicit and enforced in Postgres, server leasing, and the worker:

1. **Maximum concurrent build jobs:** `budget_max_jobs` (default `8`, hard ceiling `32`). While a
   heavy batch job holds `blocked_ci_slots > 0`, active build jobs are further capped at
   `min(budget_max_jobs, max(1, max_concurrency - blocked_ci_slots))`, preserving the held-slot
   bound. Dedicated `nix_eval` (1), `cached_build` (2), and `batch` (1) lanes keep their bounds.
2. **Oversized jobs still run alone:** A job whose expected memory exceeds `budget_memory_mib` or
   whose expected cores exceed `budget_cores_millicores` starts when it is head-of-line, zero build
   jobs are active on the worker, and `live_memory_available_mib >= budget_memory_floor_mib`. While
   it runs, `budget_free` is zero so no second build job starts alongside it.
3. **Anti-starvation reservation and wait bound:** Up to `K = 4`
   (`WORKER_BUDGET_RESERVATION_AFTER_SKIPS`) smaller non-aged-promoted jobs may backfill past a
   blocked head-of-line job `J0` (scanning at most `BUDGET_CANDIDATE_SCAN_MAX = 64` eligible queued
   jobs in exact [002-slots-and-runs.md](002-slots-and-runs.md) lease order). On the 4th skip, a
   hard reservation activates for `J0`: zero further build jobs are leased until active builds
   finish and `J0` fits (or drain to zero for an oversized `J0`). Once `J0` reaches head-of-line
   with available memory above the floor, it starts within at most `4` additional leases and one
   drain wave of at most `budget_max_jobs` active builds. See
   [002-slots-and-runs.md](002-slots-and-runs.md#budget-based-build-leasing-and-skipping) for the
   full interaction with priority and the updated aging bound `(n + 1) * (2 * H + 5)`.
4. **Memory floor:** Whenever fresh `live_memory_available_mib < budget_memory_floor_mib` (default
   `2,048 MiB`), the worker leases **no** new build job—not even a tiny or solo oversized job.

### 4. Dynamic Per-Build `--cores`

When leasing a build-lane job under budget mode, the server computes:

`assigned_cores = clamp(ceil(expected_cores_millicores / 1000), 1, max(1, floor(budget_cores_millicores / 1000)))`

and delivers it in `LeasedJobAssignment.assigned_cores`:

- Every build receives at least `1` core (never `0`, which tells Nix to use all host cores) and at
  most the worker's whole-core budget.
- For `nix_build` jobs on the build lane, `garimpo-worker` passes `--cores <assigned_cores>` to
  `nix build` (overriding `/etc/nix/nix.conf` for both derivation and flake fallback builds).
- For `step` jobs on non-deploy workers, `garimpo-worker` appends `cores = <assigned_cores>` to
  `NIX_CONFIG`.
- In fixed-slot mode, on deploy workers, or against older servers, `assigned_cores` is unset and
  `/etc/nix/nix.conf` controls build parallelism unchanged.

### 5. Outgrowing Expected Size

- **The running job itself:** Not killed for exceeding its expected size; it runs to completion
  (subject to normal timeouts and OS/cgroup limits) and records its actual peak memory and cores.
- **Sibling and subsequent jobs on the worker:** Already-running jobs continue undisturbed. Every
  10 seconds, `HeadroomSampler` (and the Nix daemon observer on `ci-server`) reports lower live
  `memory_available_mib` and `cores_free_millicores`, immediately shrinking `free_mem` and
  `free_cores` for new leases and pausing all new build leases if live memory drops below
  `budget_memory_floor_mib`.
- **Next attempts:** Expected size combines the 20-sample default-branch `p90` with an immediate
  upward ratchet from the single most recent non-cached default-branch attempt (any terminal
  outcome: `succeeded`, `failed`, `timed_out`, etc.), so a job that outgrows its baseline updates
  its expected size on the very next attempt rather than waiting for 3 runs to move p90. Failed
  attempts can only raise expected size, never lower it. When a specific job retries
  (`attempt >= 2`), including on a pull request, leasing takes the maximum of the default-branch
  baseline and that job's own prior-attempt peaks without altering any other run's baseline.

### 6. Switching Back to Fixed Slots Without a Release

Operators can configure a budget or switch a worker back to fixed slots immediately with zero
release or worker restart:

- CLI: `garimpo admin worker update --machine <name> --fixed-slots` (preserves saved budget so
  `--budget` can re-enable it; `--clear-budget` removes it).
- Web UI: on `/machines`, **Edit** switches between **Fixed slots** and **Budget leasing** and sets
  the budget. **Clear saved budget** removes it and goes back to fixed slots. An owner's workstation
  only gets the switch.
- The server switches the worker's next `LeaseJob` to fixed-slot mode immediately and advertises
  the new `build_concurrency_limit` in `HeartbeatResponse` so the worker adjusts its active build
  poller permits within one 10-second heartbeat without interrupting in-flight jobs.

---

## Step 3 (#531 — Implemented): Cross-Worker Placement and Code Rules

A worker still asks for work. When it asks, the server compares it with every other worker that
could take the job, from the state in the database at that moment. Nothing is decided at
evaluation time.

### 1. Which Workers Are Able

Speed never overrides these rules. A worker is able to run a job when all of them hold:

- its architecture and OS, capabilities, and labels match (labels only ever narrow the choice),
- its **code rule** accepts the commit,
- it is not a deploy worker (#464), and it did not give this job back because of its gate,
- it is online, not paused, and accepting work,
- for a job that lost a lease, it is a fallback worker, if any able worker is one (#462).

An evaluation cannot widen where its jobs run: each job it reports also gets the labels that the
evaluation itself required.

### 2. Whose Code a Worker Accepts

The operator sets one rule per worker, on `/machines` or with `garimpo admin worker update`:

| Rule | CLI | Accepts |
| --- | --- | --- |
| `any_run` | `--accept any-run` | Every run that garimpo runs at all |
| `person_pushed` | `--accept person-pushed` | Human pushes and explicitly approved held runs |
| `named_projects` | `--accept-project <slug>` (repeatable) | Every run of the named projects |

`named_projects` with an empty list (`--accept nothing`) accepts nothing. It is the most
restrictive choice, and each newly paired worker starts there unless its pairing token says
otherwise. Workers that were paired before this step keep `any_run`.

**Who pushed a commit** is a fact about the commit, stored in `commit_pushes`. Run priority plays
no part: since #521 a bot's push to a pull request that a person has touched keeps `normal`
priority, and it is still the bot's code.

- Garimpo records the sender type of each branch `push` and each `synchronize` of a pull request:
  `User` is a person, `Bot` is a bot, anything else is unknown.
- The **first** push of a commit in a project counts, and the row is immutable. A person who
  reopens a bot's pull request, reruns it, or fast-forwards a branch to it does not make it theirs.
- `person_pushed` refuses a commit whose pusher is unknown unless a person starts the held run.
- A push by a `User` that the project does not trust is not recorded, so it cannot claim a commit.
- The commit author and message, which the pushed code controls, are never read.
- **A person who starts a [held run](../gitops-runbook.md#hold-bot-pull-requests) vouches for its
  commit** (#779): with **Run now**, `/garimpo run` or `trigger_run`. `person_pushed` then accepts
  that run (`runs.vouched_by_person`), also when it runs again. Otherwise a job that only a
  `person_pushed` worker can run would wait until somebody pushes. The commit stays the bot's in
  every other run, such as a push to the default branch. A held run can also start because GitHub
  sends another event for its commit: a person reopened the pull request, or the project no longer
  holds bot runs. Nobody vouched for that run.
- An agent with a `write` token or a person's GitHub account counts as that person. It can thus
  bring a bot's code to a `person_pushed` worker before anybody has read it. To rule that out, let
  the worker accept only projects without bots.
- "A person" is any `User` that the project trusts, so it includes a trusted collaborator.

**The default branch follows the same rule.** A merge made by a person on GitHub creates a new
commit (merge, squash, or rebase) that this person pushed, so `person_pushed` accepts it, also
when the pull request was a bot's: the person who merged it took responsibility for it. A bot's
own merge or push to the default branch stays the bot's, and so does a bot's commit that reaches
the default branch by fast-forward.

A refused job is never handed out, even when every other worker is down. The filter is in the
query that finds jobs for a worker. It checks `worker_accepts_commit` and the run's approval in
every lane, including batch jobs. The job waits and says why. A code rule doesn't change what a
worker may publish to a cache, or how its paths are trusted.

### 3. The Score

The score is the number of default job slots (2,048 MiB and 2.0 cores each) that a worker has left
**after** it takes the job:

```
left  = headroom - expected size of the job
slots = min(left.memory / 2,048 MiB, left.cores / 2.0)     floored to 0.1
score = slots / 2   when the owner is present
      + 2.0         when the store is warm
```

- **Headroom** is the last heartbeat's free memory and cores, minus jobs leased since then that it
  cannot show yet. For a worker on a budget it is the budget's free capacity (Step 2).
- **Expected size** comes from Step 1. A cached build counts as size zero.
- **Owner present:** a workstation counts for half (`PLACEMENT_OWNER_PRESENT_DIVISOR`). It still
  wins when it has more than twice as much room.
- **Warm store:** worth 2.0 slots (`PLACEMENT_WARM_BONUS_TENTHS`), so warm beats slightly emptier
  and never beats much emptier. Garimpo does not ask workers what their store holds. It treats a
  store as warm when the worker evaluated this run, or finished the same job of the same project
  and architecture successfully in the last 24 hours (`WARM_STORE_MAX_AGE`). This is a guess:
  garbage collection can empty a store sooner. A wrong guess costs downloads and nothing else.
- **Already built (#704):** a worker that finished a Nix build of the same derivation in the last 24
  hours, in any run, comes before every worker that didn't, whatever their scores. Only fetching or
  uploading the output is left there. Between two such workers the score decides. No worker waits
  for a builder whose headroom is unknown. A push to `main` thus publishes what the pull request
  built without building it again.
- **Ties** go to the fallback worker (#462), then to the worker that asked.

Batch jobs (fuzzing and mutation) and deploy jobs are not scored. The first able worker gets them.

### 4. Offers: How Long a Worker Waits for a Better One

The queue is still pulled, so garimpo cannot push a job to the best worker. Instead, when a worker
asks and a better able worker **has room now**, the job is _offered_ to the better one: the asking
worker does not get it and is given the next job in lease order that is its own.

- **Bound:** an offer lasts at most **15 seconds** (`OFFER_MAX`) per attempt. Workers poll more
  often than that, so a healthy worker takes its offer. After it, the first able worker with room
  that asks gets the job. An attempt has one offer, which is never extended or passed on.
- **Several jobs at once:** each offer uses up room on the better worker for the rest of that
  request, so a long queue is shared out and does not all wait for one machine.
- **No room elsewhere:** a better worker without room makes nobody wait.
- **Aged jobs** (ready for more than 45 minutes) are never offered. The first able worker gets them.
- **Unknown or stale headroom** (older than 30 seconds, Step 1) never makes another worker wait.
  A worker whose own headroom is unknown yields to any able worker with known headroom and room,
  for the same 15 seconds. If nobody's headroom is known, the first worker that asks gets the job.

[002-slots-and-runs.md](002-slots-and-runs.md#offers-to-a-better-worker) says how offers meet the
lease order, aging, and budget reservations.

### 5. What You Can See

- Each job shows the worker it ran on and what decided it (`jobs.placement`, on the run page and as
  `placement` in MCP `get_run`), for example `best score: 7.0 job slots; next is ci-server with 3.0
  job slots`, `already built it, with 3.0 job slots; next is ci-server with 7.0 job slots`, `tie
  with desktop at 7.0 job slots, kept by the fallback worker`, or `offered to desktop, which did not
  take it within 15 s`.
- Each queued job says what it waits for, as `wait_reason` in MCP `get_run` and in the summary of
  its GitHub check at the time garimpo publishes it. The run page shows the first two kinds and
  offers:
  - No worker has room: `no able worker has 6.0 GiB and 2.0 cores free`,
    `paused below memory floor on ci-server`, `draining for job #412 on ci-server`,
    `no able worker has 6.0 cores that no other job has reserved`, or
    `no free batch slot on ci-server`.
  - No worker takes it: `desktop does not accept this commit: a bot pushed it`,
    `ci-server is paused by an operator`, `no x86_64 deploy worker is configured`, or
    `secrets are not allowed for this run`. A worker that accepts only named projects says
    `it accepts only other projects`, without their names, because the summary of a public
    repository's check is public.
  - It isn't ready: `waiting for jobs build, lint` or
    `run is held — waiting for a person to release it`.
  - It waits for its turn: `offered to desktop for up to 15 s`,
    `waiting behind 2 ready CI jobs for ci-server` (a batch job goes after CI),
    `waiting for next worker poll on ci-server`, or `waiting with 3 other ready jobs of the same or
    higher priority for ci-server`. The count has the jobs that these workers could run in the same
    queue. It isn't a position, because the
    [lease order](002-slots-and-runs.md#lease-order) also looks at the work that is left and at
    aging.
- Each worker shows its code rule on `/machines`, in `garimpo admin worker list`, and as
  `code_rule` and `code_projects` in MCP `list_workers`.

### 6. Unpinning Projects (for `lorenzolfm/homelab`)

`apps/garimpo/projects.yaml` pins every project except `lune` through `[defaults]`
`default_labels = ["ci-server"]`. A project loses its pin when its own `[[projects]]` entry says
`default_labels = []`. The defaults keep the pin until the last project has moved.

**Before the first project moves:**

1. Set the rules. Workers that exist today are on `any_run`:

   ```sh
   garimpo admin worker update --machine ci-server --accept any-run --fallback
   garimpo admin worker update --machine macbook --accept person-pushed
   ```

2. Pair the desktop with `--accept person-pushed` on its pairing token (Step 4). Until it is
   paired, `ci-server` is the only x86_64 CI worker, and removing a pin changes nothing for x86_64
   jobs. `lune` has no pin, so its jobs are the first that the desktop gets.

**Order**, one project per pull request, each after a day of runs of the one before:

| # | Project | Why here |
| --- | --- | --- |
| 1 | `serialmint` | Public, and has a garimpo cache to download from |
| 2 | `elo` | The same |
| 3 | `garimpo` | Has a cache and the largest closure. A mistake here slows its own fix |
| 4 | `despesas` | No garimpo cache, so a cold store builds what `cache.nixos.org` lacks |
| 5 | `palheiro` | The same |
| 6 | `hohoyou` | The same, and its collaborators' pushes count as a person's |

Then set `default_labels = []` in `[defaults]` and drop the per-project lines. For `hohoyou`, decide
first whether collaborators' code may run on a personal machine. If not, keep its pin.

**What the first job costs on a cold store.** It downloads the project's toolchain and
dependencies. For garimpo, the dev shell closure is 5.7 GiB unpacked, of which the Rust toolchain
is 2.0 GiB (measured on 2026-12-21); at 100 MiB/s that is about one minute, and more on a slow
link. A project without a garimpo cache also compiles its dependencies once. The cost is paid once
per machine, then the warm bonus keeps later runs of the same job there while the scores are close.
It is paid again after garbage collection.

**Going back** needs no release:

- One project: put `default_labels = ["ci-server"]` back in its entry. New runs are pinned. Jobs
  that were already created keep their labels, so rerun with a new push if they must move.
- One machine, at once: `garimpo admin worker update --machine desktop --pause`, or
  `--accept nothing`. Running jobs finish.

---

## Step 4 (#532 — Implemented): Workstations

A workstation is a worker whose owner also works on the machine. It takes less work while they do,
gives work back in steps when the machine is under pressure, and builds at a priority that loses to
the owner's programs. [machines.md](../machines.md#daily-driver-workstation) shows how to set one up.

### 1. Two Budgets, Set by the Owner

The owner sets both budgets in the configuration of the machine, with
`services.garimpo-worker.ownerBudgets` (or `--budget-*` and `--present-budget-*`):

- **away** applies after the owner has been away for 1 minute.
- **present** applies as soon as they are back, and whenever the worker can't tell. Zero cores and
  zero memory mean no jobs. It can't be larger than the away budget.

The worker says in each heartbeat which budget applies (`away`, `present`, or `suspended` when the
owner is present and that budget is zero), and the server leases by that budget with the rules
of Step 2. An operator can't change a budget that the owner sets, but can still choose
`--fixed-slots`, pause the worker, or change its code rule. While the owner is present, a job larger
than the budget never starts, not even alone.

When the owner comes back and the running builds don't fit the present budget, the worker first gives
back each build that is larger than that budget by itself. Then it gives back one after the other, in
the order of the next section, until the rest fits. What fits goes on. Batch jobs count too
([Step 5](#step-5-533--implemented-mutation-runs-on-the-desktop)).

**Who is there.** On NixOS, the module asks logind: the owner is away when every user session with a
seat or a terminal is idle or locked. The compositor must report idleness, as GNOME and
`swayidle idlehint` do. On macOS, the owner is present for 5 minutes after each key press or mouse
move. `ownerActiveCommand` replaces either.

### 2. Steps Under Pressure

The worker reads these signals every 5 seconds:

| Signal (`pressure.<name>`) | Hold from | Shed from | Clear below | Read from |
| --- | --- | --- | --- | --- |
| `memoryAvailableMiB` | 4096 | 2048 | above 5120 | `MemAvailable`; `vm_stat` on macOS |
| `diskUsedPercent` | 80 | 85 | 78 | The fuller disk of the store and the state directory |
| `cpuStallPercent` | 50 | 80 | 40 | `some avg10` of the slices that hold no CI (Linux) |
| `memoryStallPercent` | 5 | 10 | 4 | `full avg10` of `/proc/pressure/memory`; the kernel's level on macOS |
| `ioStallPercent` | 20 | 40 | 16 | `full avg10` of CI cgroups, else `/proc/pressure/io` (Linux) |
| `loadPercent` | 150 | 250 | 120 | Load of 1 minute as a percent of the cores (macOS) |

1. **Hold:** from the first limit the worker takes no new job. Running jobs go on. Each signal has a
   hold of its own, which ends when that signal is clear: for the disk at the first check, for the
   others after 1 minute, because they go up and down. A signal that only comes near its limit
   prolongs no other hold. The worker takes jobs again when no hold is left.
2. **Shed:** after two checks in a row at the second limit, it gives back the job that is cheapest to
   redo, then looks again after 20 seconds. Builds go first, then batch jobs, downloads and
   evaluations, and among builds the one that started last goes first, because it loses the least work.
3. **Stop everything:** only for the owner's hard vetoes, which are the availability gate's checks (a
   game, a recording, a backup, `systemd-inhibit`, the GPU, battery power) and a pause. The gate is
   checked every 5 seconds, 15 with the GPU check and on macOS.

The gate's reason shows the worst hold with its value at the last check, for example
`disk 79% full, limit 80%, jobs again below 78% (/nix/store)`. The path is the fuller of the two disks
that the worker measures, `/nix/store` and its state directory. The heartbeat measures the same two in
the same way, as `nix_store_disk_free_mib` and `disk_free_mib`. It also reports `/` as
`root_disk_free_mib`, which starts no hold. On Linux the percentage is the one of `df`. On macOS it
counts the whole APFS container, because its volumes share the free space. The worker's log has a line
when a hold opens and one when it ends, with the value that opened it (`opened_with`) and the value now
(`now`). A hold whose signal can't be read any more ends after 1 minute, and that line has no `now`.

With budgets, the gate no longer checks the disk or the owner's idle time by default. Each check is
still there for a host that sets it, and then stops everything as before.

### 3. A Shed Job

It goes back to the queue and keeps all its retries: its attempt number grows, and so does its limit.
Any other able worker can take it at once. The machine that shed it can't for 10 minutes, then 20, 40,
80 and 160 minutes each further time. The run page and MCP `get_run` say so, for example
`held from desktop for 10 more min after it was shed (435 MiB of memory available, limit 600 MiB)`.
A hold ends early only by a rerun.

### 4. Builds at Low Priority, Inside the Worker's Limit

A build runs in the process tree of the Nix daemon and not of the worker, so limits on the worker
alone don't reach it. With budgets, the NixOS module runs a **second Nix daemon**,
`garimpo-nix-daemon.service`, that only the worker's user can connect to:

- It runs in `garimpo-worker.slice`, so its builds count against the slice's `MemoryHigh` (the away
  budget) and `MemoryMax` (5/4 of it). A build that outgrows the limit is killed without touching the
  owner's programs, the other builds or the daemon.
- `garimpo.slice` and `garimpo-worker.slice` have `CPUWeight=10` and `IOWeight=10` (against `100`
  for `user.slice`), and the daemon runs with `SCHED_OTHER`, `Nice=10` and the `best-effort` IO
  class so builds yield to the owner without starving behind background daemons. The weight has to
  be on `garimpo.slice` too, because it is that slice which competes with `user.slice`.
- The host's own daemon keeps its priority, and the worker can't reach its socket. Both daemons use
  the same store and database, which Nix supports: each connection already has its own process.

**The owner's share is ~91% of the CPU** (`100 / (100 + 10)`) when CI and the owner both want every
core. The check `nixosWorkstationShare` asserts at least 85% CPU share and 80% speed (measuring
~91% CPU share and ~93% of its speed alone, with three builds on three cores). The share covers CPU
time. Builds also compete for CPU caches, memory bandwidth and boost clocks, which no priority
controls. The IO class counts only with the `bfq` and `mq-deadline` schedulers, and `IOWeight` only
with `bfq` or `io.cost`; on an NVMe disk with the scheduler `none`, `ioStallPercent` is the
protection.

**macOS** has no cgroups. The module runs the second daemon with launchd at `Nice=19`, with
`ProcessType=Background` and low-priority IO, which its builds inherit. Nothing caps their memory:
`nixCores`, `nixMaxJobs`, the budgets, and shedding by `memoryAvailableMiB` and the kernel's memory
pressure level bound it instead. Any local user can connect to that daemon, as to the host's own.

### 5. The Owner Stays in Control

`garimpo-worker-ctl` works on the machine, also when the server is away:

```sh
garimpo-worker-ctl pause        # until resumed, or until a reboot on NixOS
garimpo-worker-ctl pause 2h     # s, m, h or d
garimpo-worker-ctl resume
garimpo-worker-ctl status
```

A pause stops every job within seconds and gives it back. The worker stays connected, so `/machines`
shows that its owner paused it and until when. With `owner = "alice"`, Alice needs no `sudo`.

### 6. Older Workers

A worker without `ownerBudgets`, or a version from before this step, keeps its on-or-off gate, the
host's Nix daemon and its operator's budget.

### 7. Tests

`nixosWorkstationShare`, `nixosWorkstationSteps` and `nixosWorkstationStops` boot a VM with the real
worker, real Nix builds and a fake control plane. They cover the CPU share, priorities, the memory
limit, confinement, both budgets, one shed job under memory pressure, a game that stops every job
within 20 seconds, and pauses. The macOS module is evaluated and its scripts run on Linux; its
launchd daemon needs a Mac.

---

## Step 5 (#533 — Implemented): Mutation Runs on the Desktop

With `services.garimpo-worker.batch.enable`, a workstation also takes fuzz and mutation runs, one at
a time, in rootless Podman
([why Podman, and what confines a run](005-runner-and-isolation.md#workstations-rootless-podman-in-its-own-unit)).

### Rules for a Batch Run

- **Budget:** a run counts against the budget that applies, by its target's `cpu_millicores` and
  `memory_mib`, next to the builds and as one job of `maxJobs`. It starts only if that size is free,
  also when the machine is idle, and holds no build slots. If the owner comes back and the run doesn't
  fit the present budget, the worker stops it.
- **Priority:** Podman runs in `garimpo-worker.slice` with the same idle CPU and IO priority as
  builds.
- **Stops:** a hard veto or a pause stops a run within seconds, like every job. Under pressure, builds
  go first.
- **Which code:** the worker's code rule applies. Schedules run the default branch.
- **Which machine:** the slot names the worker
  ([capacity unit](002-slots-and-runs.md#capacity-unit)). While the worker can't take the run, the run
  page says why.

### A Run That Is Stopped Keeps Its Results

A run that has tested at least one mutant ends as `incomplete`, with its counts and missed mutants and
the reason, for example `Stopped early by the worker: veto process active.` A run that has tested
none goes back to the queue, and starts again if its slot still lasts. A run that dies because it needs
more than its memory fails with that reason, and keeps its results too: the entrypoint copies the
report out [while the run goes on](006-job-entrypoint.md).

### Sizes and Times, Measured on the Desktop

On 2026-12-22, with 32 threads, 60 GB, and other work running beside it:

| Target | Mutants | Shard measured | Time | Peak memory | New size |
| --- | --- | --- | --- | --- | --- |
| `garimpo-mutants` | 6,307 | 1 of 7 (901) | 19 to 21 min | 3.3 GiB | `--jobs 4`, 8 CPUs, 4 GiB |
| `elo-mutants` | 15,940 | 1 of 31 (515) | 1 h 42 min | 10.4 GiB | `--jobs 4`, 12 CPUs, 14 GiB |

From these, a whole pass takes about 2 h 20 min for garimpo and 52 h for elo. Neither has to fit one
night: each run takes the next shard, so garimpo is covered every 7 runs and elo every 31. A slot of
1 hour holds a garimpo shard and one of 3 hours an elo shard. A nightly run therefore doesn't need to
resume. The shard of a night that is stopped or missed waits for the next pass.

### Tests

`nixosWorkstationBatch` boots a VM with the real worker, a private registry and a fake control plane.
It covers the confinement, the image download, the limits, the budget, a game that stops a run which
keeps its results, a run out of memory, and that no container outlives the worker.

---

## Step 6 (#609 — Implemented): Budgets on Shared Nodes

On 2026-12-23, `ci-server` leased by a budget of 12 cores and 12 GiB. The builds stayed within it.
Still, after 20 minutes the node had 1 GiB of memory available, the root disk was 100% busy reading
page cache back, and the load went from 30 to 624. Two things were missing.

### 1. The Node's Own Signals

The server's rules look at the budget and at the memory that is available. They don't see that a node
is already short of page cache or waits for its disk. So a server worker that leases by budget now
reads the same signals as a workstation, with the [same steps](#2-steps-under-pressure): it first takes
no new job, then gives back one job at a time.

- **Where the numbers come from:** `/proc/meminfo` and `/proc/pressure`. Neither is namespaced, so the
  worker's pod sees the whole node. The Nix daemon observer only knows its own pod.
- **The CPU of the whole node:** `some avg10` of `/proc/pressure/cpu`, CI included. A workstation
  leaves CI out, because there only the owner's programs matter.
- **Not the disk's size:** a server's disk can be 80% full every day. `diskUsedPercent` would then hold
  the worker forever. The gate and the garbage collection still look at it.
- **The floor moves the limits:** a hold starts at least 2048 MiB above `budget_memory_floor_mib`, so
  the worker stops on its own before the server's floor does. The heartbeat's answer carries the
  floor.
- **Only by budget:** with fixed slots the worker ignores these signals, so `--fixed-slots` still turns
  all of this off. The worker learns it from the next heartbeat, within 10 seconds.
- **Unreadable signals count as pressure.** A kernel without PSI can't lease by budget at all: the
  worker reports `supports_budget_leasing = false`.

### 2. The Largest Budget That a Node Can Spare

The worker reports a limit in each heartbeat (`budget_limit`): what the node can allocate minus the
requests of all pods that run no builds. [worker.md](../worker.md#size-a-budget-for-a-shared-node) says
how to work it out.

- `UpdateWorker` refuses a budget above it, and `workers_budget_within_limit` in Postgres makes sure
  that no worker leases by one.
- If the reported limit falls below the budget in use, that same heartbeat switches the worker to fixed
  slots. The budget stays as saved. Only an operator turns it on again.
- The limit is configuration and not read from the Kubernetes API. The worker would need to list every
  pod in the cluster, and it runs code from pull requests.
- A workstation has no limit: its owner sets the budgets themselves.

### 3. Tests

`worker/src/node.rs` simulates a node on a fake `/proc`: jobs that use memory, other pods that take
more, and a disk that gets busy. New leases stop above the floor, and start again after a minute without
pressure. An end-to-end test runs the real worker against the real server with a memory limit that no
machine meets.

## Step 7 (#723 — Implemented): The Memory of the Nix Daemon

All Nix builds of `ci-server` run inside one Nix daemon, in a pod with a limit of 10 GiB. Between 09:00
and 14:05 UTC on 2026-12-26, that daemon restarted about 12 times. Kubernetes only keeps the reason of
the last restart, and that one was an out-of-memory kill. Each time, every build in the daemon died, and
the jobs ended with "maybe it crashed?". Two things were wrong. Fixed slots never compared the size of a
job with the memory of the worker, so `test` (10,292 MiB) went to a daemon that can't hold it. And the
expected size of `server` was 262 MiB, although it compiles the whole server.

### 1. What the Worker Reports

A worker that has a Nix daemon observer sends the daemon's memory limit in each heartbeat. The
observer gets it from `--daemon-memory-limit-bytes`, or from the daemon's cgroup with
`--daemon-cgroup`. On `ci-server` the Kubernetes Downward API fills in the option from the pod's own
limit, so the number is only in one place. The server needs no setting, and a changed limit counts
from the first heartbeat after the pod restarts with it.

- The server stores the limit (`workers.nix_daemon_memory_limit_mib`) and works out the **room** for
  builds: the limit minus 1 GiB, or minus a quarter of a limit below 4 GiB. That part is for the
  daemon itself, the evaluator's requests to it and measurements that are a little low. `ci-server` has
  a room of 9,216 MiB.
- While the observer doesn't answer, for example because the daemon restarts, the last limit stays.
- A worker without an observer, or whose daemon has no limit, sends nothing and has no such bound.

### 2. The Rule

The bound applies to the build lane of each worker with a limit, on fixed slots and by budget. Free
memory is the room minus the expected memory of the build jobs that the worker holds. Each lease
records that size (`jobs.leased_expected_memory_mib`), so the sum of the leases never exceeds the room.

- **A job larger than the room** never goes to this worker, and the worker doesn't see it: it takes the
  next job, and its batch runs don't wait for the large one. If no other worker can run the job now, it
  waits. A fallback worker that can't hold a lost job doesn't keep it from the others either.
- **A job that fits the room but not what is free** waits. On fixed slots, no job behind it passes it, so
  it can't starve. By budget, the [bounded skips](#3-hard-bounds) apply.
- **A job without a measured size** counts as 2,048 MiB, or as one slot's share of the room if that is
  less.
- **By budget**, the budget's memory is at most the room. A job larger than the budget still runs alone,
  but only up to the room.
- **Not counted:** evaluations run in the worker's pod, which has its own limit. Cached builds only
  download.

The rule uses the leases and not the daemon's available memory. The page cache of a build counts as used
memory there, so a daemon that is nearly idle can look full, and a large job would never start.

If a build uses more than its expected size, the sum of the real use can still pass the limit. The next
lease then knows the larger size: a measured attempt on the default branch counts at once, also one
that failed, and so does an earlier attempt of the same job.

### 3. A Build That Compiled Nothing

`server` is a set of small builds. On `main`, most of them come from the store, because the pull request
has just built them. The job then uses 10 to 15 seconds of CPU and 130 MiB. A pull request that changes
the server compiles for 24 minutes of CPU time and used 8,973 MiB. Only samples of the default branch
counted, and all of them were small.

So the expected size now has a floor: the p90 of the last 20 **full builds**. A full build used at least a
quarter of the CPU time of the busiest of the last 40 samples of that key. The floor is computed for the
default branch and for pull requests separately, and the larger one counts.

A pull request can raise a size this way. At worst, a job then waits for a larger worker until newer
samples replace that one, or for 30 days.

### 4. When It Still Runs Out of Memory

The worker counts the kernel's kills (`oom_kill` in `/proc/vmstat`) from the start of the job. If the
connection to the daemon breaks and the count went up, the job's summary says "out of memory on ci-server
(limit 10 GiB)" and not "Nix daemon disconnected". The count is the node's, so a kill in another pod
during the same job can be the wrong reason when the daemon restarts for another one.

The attempt runs again like after any [infrastructure failure](../worker.md#automatic-retries).
`garimpo.jobs.out_of_memory` counts it for the worker and the check.

For a build on a limited daemon, the server saves the limit and worker name at lease time.
If the worker reports a memory kill, the limit becomes a floor on the job's expected memory
for 30 days. Even after the retry avoidance expires, a daemon with the same or a smaller limit
has too little room. A step measures its command and descendants. A separate Nix daemon builds
outside that process tree, so a small peak on a successful retry cannot rule out a large build.

If the lease overlapped another build lease, either build might have caused the kill. The floor
then applies only to retries and reruns of that job. The server marks both leases when they
overlap, since the other build may finish before the kill report arrives. For a solo build the
floor also applies to later runs of the same project, job name and architecture on any branch.

### 5. What You Can See

- `/machines`, `garimpo admin worker list` and `nix_daemon_memory` in MCP `list_workers` show the limit
  and the room.
- A waiting job says `ci-server can't run it: it needs 10.1 GiB, and the Nix daemon there has 9.0 GiB
  for builds` or `waiting for 6.5 GiB of the Nix daemon's memory on ci-server`.

### 6. Tests

`database/tests/placement.rs` leases six jobs to `ci-server` in six orders, on fixed slots and by budget.
The four large sizes were measured on 2026-12-26: `test`, `server`, `clippy` and `quickstartFlags`. No
plan leases more than the room, and `test` never starts there. Another test gives `ci-server` and the
desktop one run, and `test` goes to the desktop.

---

## Step 8 (#740 — Implemented): Cores Reserved on Fixed Slots

Step 2 reserves CPU and memory for each build, but only on a worker with a budget. A worker with fixed
slots counted jobs and, since Step 7, the memory of its Nix daemon, but not cores. So four builds that
each use 6 cores could start on 8 cores. Now such a worker reserves the measured cores of each job too.

### 1. What a Job Reserves

The server writes `jobs.reserved_cores_millicores` when it leases a job, and clears it when the job
goes back to the queue. The column is set only for jobs that count against the cores of their worker:

| Lane | Fixed slots | Budget |
| --- | --- | --- |
| Build | Expected cores | Expected cores, as `leased_expected_cores_millicores` |
| Evaluation | Expected cores | Nothing: live free cores show it |
| Cached build | Nothing | Nothing |
| Batch | The target's `cpu_millicores` | The same with the owner's budget, else nothing |

- **Expected cores** come from [Step 1](#3-expected-job-size-rule-and-anti-gaming): the p90 of up to 20
  attempts on the default branch, raised by the latest one, by
  [full builds](#3-a-build-that-compiled-nothing) and by earlier attempts of the same job.
- **A job without measurements** counts as 2.0 cores, or as one slot's share of the cores if that is
  less. So builds that nobody has measured still fill every slot of a small worker.
- A deploy worker reserves nothing. A worker so old that it asks for any kind of job in one request
  reserves only the cores of its batch jobs.

### 2. How Many Cores a Worker Has

It is the `cpu_cores` of its heartbeat, or the budget's cores while a worker with a budget is on fixed
slots because its headroom is unknown.

With `--nix-daemon-observer`, the builds run in the Nix daemon's pod and not in the worker's. So the
worker reports the CPU limit of that pod, but never more CPUs than the node has. Before, `ci-server`
reported the 8 cores of its own pod, which run no build. The worker keeps the last limit when the
observer doesn't answer.

### 3. When a Build Waits

A build starts on a free slot when its expected cores fit into what is left, or when no other build
runs on the worker. The second rule lets a build that is larger than the worker run, and it means that
evaluations and batch jobs can never keep every build out. In both cases, the build also has to fit in
[the memory of the Nix daemon](#2-the-rule).

- **No build passes another.** If the first build in line doesn't fit, the worker starts none until
  one ends. A large build can't starve behind small ones, and the
  [aging bounds](002-slots-and-runs.md#budget-based-build-leasing-and-skipping) for fixed slots stay
  as they were.
- **Evaluations and cached builds never wait** for cores. An evaluation reserves its own, so fewer
  builds start beside it.
- **Batch jobs** don't take the cores that a waiting build needs: while one waits for cores, no batch
  job starts. A build that waits only for the Nix daemon's memory doesn't stop them.
- **Offers:** a better worker without enough unreserved cores has no room, so nobody waits for it.
- **`--cores` stays unset.** The reservation decides when a build starts, and `/etc/nix/nix.conf` still
  decides how many threads it gets.
- **Memory** is reserved only out of the Nix daemon's limit (Step 7). The rest still takes a budget.

### 4. Seeing It

A waiting build says `no able worker has 6.0 cores that no other job has reserved`. If it lacks both the
Nix daemon's memory and cores on a worker, it names the memory.
[worker.md](../worker.md#cores-reserved-on-each-worker) has a query for the reserved and the available
cores of each worker.

### 5. Going Back

There is no switch. A worker that should start more builds needs more cores: a higher CPU limit on its
Nix daemon, or a budget. A server from before this step ignores the column, so rolling back is safe.

### 6. Tests

`database/tests/placement.rs` covers builds that wait for cores, a build larger than the worker,
evaluations, batch jobs, unmeasured builds, a budget without headroom, offers, and a worker that also
has a limit on its Nix daemon's memory.
