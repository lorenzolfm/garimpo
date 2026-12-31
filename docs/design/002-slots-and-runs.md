> Historical design note imported from standalone `garimpo` (`37a48d5`). See ADR-003 (#29 / #34) for how this maps into the unified `garimpo` platform.

# Slots and Runs

This note defines what a **capacity unit**, a **slot**, and a **run** mean in `garimpo` for
fuzzing and mutation testing, specifies behavior at the edges (overrunning a slot, preemption,
and crashes), and records the contract of the pure `scheduler` crate (issues #1 and #9).

The v1 model favors simplicity and predictable scheduling while keeping clean seams so planned
extensions fit without redefining core terms. For the resource-aware placement design across
workers (live worker headroom, per-job sizing, and planned budget-based placement), see
[008-placement.md](008-placement.md).

## Core Definitions

### Capacity Unit

A **capacity unit** is one exclusive schedulable execution slice identified by a bounded slug
(`CapacityUnitId`, e.g. `homelab-2-slot-1`) with explicit CPU (`cpu_millicores`) and memory
(`memory_mib`) budgets.

- **Exclusive:** at most one active run occupies a capacity unit at a time.
- **Scale-invariant:** on a single-box setup with one worker, a capacity unit represents the
  whole machine; if `garimpo` later scales across multiple machines or isolated workers per
  machine, the booking and scheduling semantics stay unchanged.
- **A worker's name is a capacity unit.** Nothing else declares it: a slot on `desktop` runs only on
  the worker `desktop`, whatever labels the project asks for. While that worker is off, paused or
  vetoed, the job waits for it until the slot ends. The same holds for a slot on the worker
  `homelab-2`. A capacity unit that names no worker, such as `homelab-2-slot-1`, goes by labels.

### Slot

A **slot** is an explicit booking of **one capacity unit for a fixed half-open time window
`[starts_at, ends_at)`** for one project and one test kind (`fuzz` or `mutation`).

- **Exclusive:** no two non-cancelled slots on the same capacity unit may overlap. Adjacent
  intervals `[a, b)` and `[b, c)` do not overlap and are always allowed.
- **Fixed boundaries:** a slot never pushes back the next booking.
- **Explicit in v1:** every v1 run is explicitly booked in a slot. There is no background
  idle-time loop enabled in v1.
- **Build time is included:** compiling harnesses or targets happens inside `[starts_at, ends_at)`
  so slow builds cannot delay subsequent bookings.

What `[starts_at, ends_at)` means depends on the test kind:

| Test kind | Meaning of `[starts_at, ends_at)` | Natural completion |
| --- | --- | --- |
| **Fuzzing** | Time budget (no natural end). | Budget expires or all targets crash. |
| **Mutation** | Time cap / estimate (varies by diff). | Every mutant has been evaluated. |

### Run

A **run** is one execution of **one test kind** (`fuzz` or `mutation`) for **one whole project**
at a pinned commit, bound to a single slot (or unattached for future idle-time runs).

- **Whole-project scope in v1:** booking targets a whole project (all enabled fuzz targets or the
  project's mutation suite) rather than requiring separate per-target bookings.
- **Per-target visibility:** even though a run is booked per project, `garimpo` tracks and
  exposes per-target status, elapsed time, and findings (`run_targets`).
- **Fuzzing budget split:** remaining slot budget is split deterministically across enabled fuzz
  targets in equal time slices (with deterministic remainder distribution). When a target crashes
  early, its unused time is redistributed across the remaining targets.
- **Mutation execution:** mutants are evaluated sequentially or in batches until all mutants
  finish or the slot reaches `ends_at`.

## Run Lifecycle and States

A run moves through `scheduled -> running -> stopping -> <terminal>` (or directly to a terminal
state when finishing early, failing to start, or being cancelled before launch).

| Terminal state | Applies to | Meaning |
| --- | --- | --- |
| `completed` | Both | Fuzz budget finished cleanly, or all mutants evaluated before `ends_at`. |
| `crashed` | Fuzzing | At least one fuzz target found a crash input. |
| `incomplete` | Mutation | Hit `ends_at` early; partial results and `tested / total` are kept. |
| `preempted` | Both | Stopped early (manual cancel or booked slot); partial outputs kept. |
| `failed` | Both | Build, harness, or runner error (distinct from crashes or mutants). |

Inside a fuzz run, each target tracks its own state (`pending`, `running`, `completed`, `crashed`,
`preempted`, `skipped`, `failed`), elapsed seconds, and crash artifact reference if any. If a
fuzz run is preempted after one or more targets already crashed, the overall run ends as
`preempted` while the per-target breakdown still surfaces every crash found.

A CI run has its own states: `pending`, `waiting`, `running`, then `succeeded`, `failed` or
`cancelled`. It is `running` while at least one job is on a worker, and `waiting` when it has started
but all of its unfinished jobs are queued. It can move between the two many times. A project can also
[hold bot pull requests](../gitops-runbook.md#hold-bot-pull-requests): such a run is `held` until a
person asks for it, and no worker leases its jobs.

A job of a push run can start out as `succeeded` with the result of its pull request run. No worker
leases it, and jobs that need it can start at once. See
[Reuse Pull Request Results](../gitops-runbook.md#reuse-pull-request-results).

## Lease Order

A worker that has a free slot leases one job per request. Gate projects come before shadow
projects. Within each group, jobs go by the run's priority (`high`, `normal`, `low`), then by the
[expected work left](#expected-work-left) in their run, the least first. So a run that only waits for
its last job goes before one that has just started. The jobs of one run go by age. A job that has
waited for more than 45 minutes goes ahead of the other ones of its priority.

Run priority is assigned when a run is created. It changes only when a person starts a held run,
which gives the run the priority of a person's pull request. A rerun keeps it. Pushes get `high`
priority. For pull requests, a delivery whose GitHub sender is a `User` gets `normal` priority and
marks that open pull request as human-touched: later pushes by a `Bot` or an unknown sender type to
the same pull request keep `normal` priority while it stays open. Closing the pull request clears
that mark, and reopening it without a `User` sender starts fresh at `low`. Pull requests that only
bots have pushed to stay `low`.

A project can [raise its pull requests](../gitops-runbook.md#raise-the-priority-of-pull-requests)
with `pull_request_priority = "high"` in `projects.toml`. Each of its pull request runs that would
get `normal` priority then gets `high`, and `priority_reason` is `project_setting`. Nothing else
changes: bots, schedules and manual runs keep their priority, and the setting does nothing in a
shadow project. Among `high` runs the one with the least work left goes first, whether it is a push
or a raised pull request.

A job that has been ready for more than 45 minutes (`LEASE_AGING_AFTER`) is _aged_. Aged jobs go
before the other jobs of their priority, the oldest first, however much work their run has left.
Aging can also move a job ahead of higher-priority work, with these limits:

- While aged jobs run on the worker, another aged job cannot move ahead of work whose priority is
  higher than that of the lowest-priority aged job running there. Aged low-priority jobs thus take
  at most one slot by aging while higher-priority jobs are ready. They use every slot when nothing
  else is ready.
- Aging never decides two leases in a row. After an aged job moves up, the next lease goes by the
  run's own priority. On a worker with one slot, aged and high-priority jobs therefore alternate.

CI build slots, Nix evaluations, cached Nix builds, and batch jobs are separate queues (lanes), and
each queue applies these rules on its own.

This gives a bound. Suppose no job stays active for more than `H` later leases from its queue, with
`H` at least 1. Any number of jobs of other runs can pass a job, but only until it is aged. From then
on, if `n` older jobs wait ahead of it in the same queue, it is leased within `(n + 1) * (2 * H + 1)`
leases. If no aged job is active and aging did not decide the last lease, `1 + n * (2 * H + 1)`
leases are enough. So a job waits at most 45 minutes plus that many leases. The newer jobs that
passed it don't count in `n`. The bound does not cover a shadow project's job while gate work is
ready. It holds for any stream of small runs or `high` jobs, so neither small pull requests nor
raised ones can starve another gate project.

### Expected Work Left

When a worker asks for a job, the server adds up how long the unfinished jobs of each active run are
expected to take, with `runs_by_work_left`. Running jobs count in full, and so do jobs that wait for
other jobs. Each job counts with the mean time of the last 20 (`EXPECTED_SIZE_WINDOW`) attempts of the
same check, in the same project and for the same architecture.

- **What counts:** only attempts that succeeded on the default branch in the last 30 days. Failed
  attempts can end early, and would make a check look short.
- **Builds and downloads are separate:** a build whose output is already in a cache is compared by
  its earlier downloads, and every other build by its earlier real builds.
- **No history counts as average:** such a job counts as the mean of the last 500
  (`AVERAGE_DURATION_WINDOW`) attempts of all projects of its kind: evaluations, downloads, or real
  builds and steps. If there are none either, each job counts the same, so the run with the fewest
  jobs left goes first.
- **A pull request can't make its own run look short:** its attempts never count, and nothing in
  `ci.toml`, the flake or the logs sets a duration. A pull request that puts slow work into a check
  that is quick on the default branch still gets the place of the quick check. The 45 minutes bound
  what this costs other jobs.
- **An older run of a branch goes first:** it counts as having at most as much work left as any newer
  run of the same branch. Otherwise the deploy of a newer push could pass a ready deploy of an older
  one, and the older commit would be deployed last.
- **An evaluation counts alone:** until it ends, garimpo doesn't know the other jobs of the run.
- **Fuzz and mutation jobs go by age.** Their slot sets how long they run, and not the check.

The mean is used and not the median, because some checks are quick on most commits and slow on the
others. The median hides the slow ones, and a slot that such a check takes is lost for as long as it
runs.

The order is by run and not by job because a pull request waits for its last job. With the shortest
job first, the last job is usually a long one that newer short jobs keep passing.
[#756](https://github.com/lorenzolfm/garimpo/issues/756) replayed three days of real jobs through
both orders: the mean time until a pull request run finished fell from 44 to 22 minutes, and runs on
`main` took as long as before.

### Budget-Based Build Leasing and Skipping

When a non-deploy worker uses budget-based leasing on the `build` lane (see
[008-placement.md](008-placement.md)), the same lease order (gate before shadow, priority with
bounded aging, aged jobs, expected work left, then `created_at` and `id`) governs which jobs are tried
first, scanning at most `64` eligible queued build jobs (`BUDGET_CANDIDATE_SCAN_MAX`):

- **Head-of-line first:** The highest-order eligible job `J0` is always leased if its expected
  size fits in both free budget and fresh live headroom, or if `J0` exceeds the worker's whole
  budget and no other build job is active (provided live available memory is at or above the
  worker's memory floor).
- **Bounded backfilling (`K = 4` skips):** If `J0` does not fit right now, smaller jobs behind `J0`
  are tried in exact lease order so small jobs can run while long builds occupy most of the budget.
  The worker tracks `(budget_reserved_job_id, budget_reserved_skips)` for the blocked head-of-line
  job. At most `K = 4` (`WORKER_BUDGET_RESERVATION_AFTER_SKIPS`) smaller jobs may bypass `J0`. Once
  `4` jobs have skipped `J0`, a **hard reservation** holds for `J0`: the worker leases zero further
  build jobs until active build jobs finish and `J0` fits (or all active builds drain to zero for
  an oversized `J0`). At that point at most `budget_max_jobs` (hard cap `32`, default `8`) active
  builds are running, so once `J0` reaches the head of the queue (with available memory above the
  floor) it starts within at most `4` additional leases and one drain wave of the currently running
  builds.
- **A reserved job keeps its place:** from its first skip on, `J0` goes before the other jobs of its
  priority. One that arrives later is thus a skip like any other, and can't become the head and pass
  `J0` without being counted. Only aged jobs and jobs of a higher priority still go ahead of `J0`.
- **Interaction with priority and aging:** A job behind `J0` that is aged and has priority lower
  than `high` (so leasing it would use aging or lower the worker's aging ceiling) never backfills
  past a blocked head-of-line job; it runs when it reaches head-of-line. Consequently, backfilling
  never consumes the single active aging slot or flips `last_ci_lease_promoted` away from a blocked
  aged head-of-line job. Because an aged head-of-line job already has effective priority `high` and
  goes before every job that is not aged, at most `K = 4` non-aged jobs can bypass it before the hard
  reservation drains active jobs and leases it.
- **Workstations:** while the owner is present, a job larger than the present budget is passed over
  without a skip or a reservation. A job that a worker shed is held from that worker for 10 to 160
  minutes, and from no other
  ([008-placement.md](008-placement.md#step-4-532--implemented-workstations)).
- **Updated aging bound:** Under budget-based leasing (with live available memory at or above the
  memory floor), each head-of-line aged turn adds at most `K = 4` backfilled leases before the aged
  job itself is leased. With `H >= 1` as above and `n` older jobs waiting ahead of an aged job in
  the `build` queue, it is leased within `(n + 1) * (2 * H + K + 1)` leases (for `K = 4`,
  `(n + 1) * (2 * H + 5)`), or `(K + 1) + n * (2 * H + K + 1)` (`5 + n * (2 * H + 5)`) if no aged
  job is active and aging did not decide the last lease. In fixed-slot mode (`K = 0`), this reduces
  identically to `(n + 1) * (2 * H + 1)` and `1 + n * (2 * H + 1)`.

### Offers to a Better Worker

The lease order decides which job a worker is considered for first. Placement
([008-placement.md](008-placement.md#4-offers-how-long-a-worker-waits-for-a-better-one)) then decides
whether this worker or a better one gets it. A job that is offered to a better worker is passed over
by the worker that asked, which goes on with the next job in lease order.

- **Bound:** an offer delays a job by at most 15 seconds per attempt, plus the time until the next
  able worker asks. After that it is back in its place in the order for every able worker.
- **Aging:** a job that has been ready for more than 45 minutes is never offered. The aging bounds
  above count leases of aged jobs, so offers do not change them.
- **Lanes and slots:** offers reserve nothing. They take no slot in any lane, and each lane keeps
  its limits.
- **Budget skips:** passing over an offered job is not a skip and does not count toward `K`. If the
  worker holds a reservation for the offered job, it keeps the reservation with the same count, and
  the reservation doesn't block its other jobs while the offer lasts. The worker holds one
  reservation, so skips of the next job are not counted until the offer ends.
- **Deploy and batch jobs** are never offered.

A job that every able worker's code rule refuses stays in the queue. It takes no turn from the jobs
behind it, because the worker that refuses it never sees it.

### Dedicated Lanes

A worker runs four bounded lanes concurrently so evaluations and cached builds do not queue behind
long builds:

- **Build lane (`build`):** runs real `nix_build` jobs (those evaluated as `not_built` or
  `unknown`, those with `rebuild = true`, and those demoted via `require_build_slot`) and all
  `ci.toml` `step` jobs.
  - In **fixed-slot mode** (the default, and always used for deploy workers, older workers, or
    workers with unknown/stale headroom), concurrency is `max_concurrency`, reduced by
    `blocked_ci_slots` during a heavy batch job (minimum `1`). Except on deploy workers, a build also
    needs its measured cores to be unreserved. If the first in line has to wait for them, no other
    build passes it
    ([008-placement.md](008-placement.md#step-8-740--implemented-cores-reserved-on-fixed-slots)).
  - In both modes, the jobs together stay within
    [the memory of the worker's Nix daemon](008-placement.md#step-7-723--implemented-the-memory-of-the-nix-daemon)
    when the worker reports its limit. A job that must wait for that memory holds back the jobs behind
    it on fixed slots. A job that can never fit is passed over.
  - In **budget mode**, concurrency is governed by the worker's operator-configured CPU/memory
    budget and fresh live headroom up to `budget_max_jobs` (default `8`, maximum `32`), pausing
    below `budget_memory_floor_mib` (default `2,048 MiB`). While a heavy batch job holds
    `blocked_ci_slots > 0`, active build jobs are additionally capped at
    `max(1, max_concurrency - blocked_ci_slots)`, preserving the exact held-slot bound.
- **Evaluation lane (`nix_eval`, concurrency 1):** runs at most one `nix_eval` at a time per
  capable non-deploy worker, independent of busy build slots or held CI slots. Evaluation memory is
  bounded by the worker's `EvalLimits` (`--memory-ceiling-mib`, default 8,192 MiB ceiling with a
  25% headroom reserve -> at most 6,144 MiB across 3 sub-workers of 2,048 MiB each, or smaller when
  configured for the worker pod's limit, alongside `homelab-2`'s 16 GiB shared Nix daemon). Because
  at most one evaluation runs at once (down from up to `max_concurrency` previously), peak
  evaluation memory does not increase.
- **Cached-build lane (`cached_build`, concurrency 2):** runs `nix_build` jobs evaluated as `local`
  or `cached` with `rebuild = false` and `require_build_slot` unset, independent of busy build
  slots. The worker decides "already exists" using its own Nix daemon and trusted caches—never from
  PR-controlled `ci.toml`, flake outputs, or logs:
  - When `nix-store --serve` (`QueryValidPaths`, locking enabled, substitution disabled) confirms
    every output path is already valid in the local Nix store, the job succeeds immediately without
    spawning `nix build`, while still running machine-origin checks and default-branch cache
    uploads/pinning.
  - When outputs must be fetched from a trusted cache, the worker first runs
    `nix build --dry-run --no-link --max-jobs 0 --log-format raw` (30s timeout) and only fetches
    when zero derivations would be built and the missing closure is within the fetch bounds (at
    most 256 paths, 256 MiB download, and 1 GiB unpacked, 5m timeout), then realizes with
    `--max-jobs 0` so the cached lane can never build.
  - If any output is missing from trusted caches, exceeds the fetch bounds, or fails substitution,
    the worker releases the lease with `refund_attempt = true` and `require_build_slot = true`.
    Postgres enforces that `require_build_slot` is monotonic and excludes the job from
    `cached_build`, so it runs once in a regular build slot and cannot loop.
- **Batch lane (`batch`, concurrency 1):** runs `fuzz` and `mutation` jobs, yielding to ready build
  slots when CI build capacity is free and holding CI build slots during heavy batch jobs as before.
  On a workstation with owner budgets a batch job counts against the budget by its `cpu_millicores`
  and `memory_mib` instead, and holds no build slots
  ([008-placement.md](008-placement.md#step-5-533--implemented-mutation-runs-on-the-desktop)).

Deploy workers (`--label deploy`) only lease `step` jobs declaring secrets on `build` and never
poll `nix_eval` or `cached_build`. While they have no such job, they can run a [prepare
command](012-prepare-commands.md), which is not a job and holds no slot. Older workers that omit the
requested lane in `LeaseJobRequest` continue leasing all supported CI kinds into their
`max_concurrency` build slots, and new workers only activate dedicated lanes once the server
advertises `dedicated_lanes` in `HeartbeatResponse`.

### Repeated Evaluations

A `nix_eval` job can report its jobs more than once per run: after a retry on another worker, a lost
response or a rerun. The run keeps the jobs of the first report, and `ReportEvalJobs` accepts a
later one only if it has the same jobs. The order of jobs, dependencies and labels doesn't matter.

Three things may differ, and the server ignores what the later report says about them:

- **`cache_status`** depends on the store and the caches of the worker that evaluates. It only picks
  the first lane, and a build that the cached-build lane can't fetch moves to a build slot. The jobs
  keep the status of the first report, because the database doesn't let the `spec_json` of a build
  change and the performance page reads the status from finished builds.
- **`reuse_key`** can depend on the version of the worker, and is immutable too.
- **`max_attempts`** may be lower than the stored one, because retries and reruns raise that.

The size that a job is expected to need isn't in the report. The server derives it from earlier
runs. See [008-placement.md](008-placement.md).

The server refuses every other difference, such as a new or missing job, another dependency, label,
architecture or `drv_path`. The error names the first one, for example "`release` no longer depends
on `test`". The run then fails, because its jobs may not be the ones that the commit needs.

### Nix Roots

Each worker keeps temporary Nix garbage-collection roots for at most 64 evaluated runs whose
`nix_build` jobs have not finished, keeping their derivations and outputs alive until the server
confirms no `nix_build` remains. Roots are shared across run priorities by reserving headroom for
higher-priority runs:

- `low` runs may lease a `nix_eval` and take a root only while fewer than 16 roots are held on the
  worker (reserving 48 roots for `normal` and `high`).
- `normal` runs may lease a `nix_eval` and take a root only while fewer than 48 roots are held
  (reserving 16 roots for `high`).
- `high` runs may take any free root up to the 64-run limit, except raised pull requests. Those have
  the limit of `normal` runs.

Raised and `normal` runs thus wait for the same roots. If raised runs could take the last 16, a
steady stream of them would keep 48 or more roots in use, and no `normal` run could start an
evaluation. With one limit, each root that frees up below 48 is open to both, and the aging bound
decides between them. The last 16 roots stay free for pushes, and `low` runs wait behind raised runs
as they do behind `normal` ones.

The server counts the worker's rooted runs (runs evaluated by the worker with unfinished
`nix_build` jobs plus active `nix_eval` jobs on that worker) and filters `nix_eval` eligibility by
the run's own limit, not its aged priority. Lease aging therefore cannot start a new
lower-priority run once its root limit is reached, while the aging bound above continues to hold for
jobs of runs that already started.

The worker enforces the same priority limits when reserving a root. If an evaluation finds no free
root for its run's priority, it releases its lease back to the queue without using an attempt and
without failing the run.

## Edge Cases

### Graceful Stop Protocol

Whenever an active run must stop early (slot end, manual preemption, or idle preemption),
`garimpo` executes one bounded shutdown path:

1. At `ends_at - grace_period` (or immediately upon preemption), transition the run to `stopping`
   and emit `RequestGracefulStop`.
2. Allow up to `grace_period` — bounded by `ends_at` so fixed slot boundaries are never breached
   — for the runner to flush corpora, crash inputs, logs, and completed mutant outcomes.
3. At `min(ends_at, stopping_at + grace_period)` (or past `ends_at` in any non-terminal state),
   emit `ForceKill` and release the capacity unit immediately once the runner exits.

### Overrunning a Slot

- **Fuzzing:** cannot overrun because `ends_at` is its time budget. Graceful stop begins at
  `ends_at - grace_period` so corpora flush before `ends_at`.
- **Mutation testing:** does **not** push back the next booking and does **not** auto-resume in
  v1. At `ends_at - grace_period` it enters `stopping`, flushes completed mutant outcomes, and
  ends as `incomplete` (`slot_ended`) preserving `tested / total` progress counts.

### A Slot Whose Worker Doesn't Run It

A run that no worker started before its slot ended is `cancelled`, and says why the worker didn't
take it, for example:

- `Not started before its slot ended: desktop is offline since 2026-12-17 01:00 UTC`
- `Not started before its slot ended: waiting for desktop: veto process active`
- `Not started before its slot ended: desktop: its budget with its owner present is below 4.0 GiB and
  8.0 cores`

`worker_lost` is only for a run that started on a worker that then went silent. It names the worker
and when it last reported.

### Being Preempted

- In v1, preemption happens when an operator manually cancels or preempts an active run to free
  the capacity unit.
- `garimpo` runs the bounded graceful-stop protocol, keeps all partial outputs, marks the run
  `preempted`, and frees the capacity unit as soon as the runner exits.
- For fuzz runs, finished targets keep `completed` or `crashed`, the interrupted target becomes
  `preempted`, and unstarted targets become `skipped`.

### Crashing

- **Fuzzing (code crash found):** "stop on first crash" applies **per target**. When a target
  crashes, `garimpo` saves the crash input and metadata, marks that target `crashed`,
  redistributes its unused time budget across remaining targets, and continues so one broken
  target does not starve the rest of the project. The overall run ends as `crashed`.
- **Mutation testing:** a failing test on a mutant is a normal "killed" outcome, not a crash.
- **Runner / build failure (both kinds):** compilation errors, OOM kills, or harness startup
  errors stop the run as `failed` (never `crashed`), preserve logs and partial outputs, and
  release the rest of the slot.

### Finishing Early

When a mutation run evaluates all mutants before `ends_at`, or every fuzz target in a project
crashes before `ends_at`, the run transitions immediately to its terminal state (`completed` or
`crashed`) and releases the capacity unit. Subsequent bookings keep their fixed start times.

## Pure `scheduler` Crate Contract

The `scheduler` workspace crate implements the scheduling and slot-booking rules as pure,
deterministic functions with zero I/O (taking explicit `time::OffsetDateTime` timestamps):

- **Bounded domain types:** `CapacityUnit`, `CapacityUnitId`, `TimeWindow`, `GracePeriod`,
  `TestKind`, `SlotStatus`, `RunState`, `TargetState`, `BookingCandidate`, `BookedSlot`,
  `RunOrigin`, `ActiveRunState`, `ActiveRun`, `IdleCandidate`, `StopReason`, and `ScheduleAction`.
- **`can_book(existing_slots, candidate)`:** rejects any overlapping non-cancelled slot on the
  same `CapacityUnitId` using half-open `[starts_at, ends_at)` semantics; order-independent.
- **`allocate_fuzz_slices(remaining_seconds, targets)`:** deterministic equal time split with
  exact remainder handling.
- **`plan_tick(now, grace_period, booked_slots, active_runs)`:** deterministically emits
  `ForceKill`, `RequestGracefulStop`, and `StartSlot` actions while enforcing at most one active
  run per capacity unit and fixed slot boundaries.
- **`plan_tick_with_idle(..., idle_candidates)`:** forward-compatible hook that schedules idle
  fuzzing only on free capacity units outside upcoming booked-slot grace windows and preempts
  active idle runs via `StopReason::BookedSlotPreemption` before a booked slot starts.

## Planned Future Extensions

Out of scope for v1, kept compatible with the types and protocols above:

- **Idle-time fuzzing in configured open windows:** running fuzzing automatically during open
  windows (e.g. overnight) using `IdleCandidate` and the same `preempted` graceful-stop protocol
  whenever a booked slot arrives.
- **Mutation checkpoint and resume:** resuming an `incomplete` mutation run in a later slot by
  skipping already-evaluated mutants. A nightly run doesn't need it: each night takes the next shard,
  and a shard fits its slot
  ([measured](008-placement.md#sizes-and-times-measured-on-the-desktop)). It would help a target
  whose smallest shard, 1 of 31, is longer than its slot, or a machine that stops most nights.
- **Per-target tuning and booking:** weighting budgets across targets or booking individual
  targets directly on top of the existing per-target breakdown.
