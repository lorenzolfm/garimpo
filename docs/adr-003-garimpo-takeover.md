# ADR-003: This Repository Becomes `garimpo` and Takes Over the Standalone `garimpo` Project

- **Status:** Accepted (implementation in progress, see "Implementation status" below)
- **Date:** 2026-12-12
- **Issue:** [lorenzolfm/garimpo#29](https://github.com/lorenzolfm/garimpo/issues/29)
- **Related:** #30 (port the domain code), #31 (retire the old repo), #32 (rename `ci` → `garimpo`), #3, #12–#18, #22, #24, #25, #27, [ADR-001](adr-001-shared-rust-nix-ci.md), [ADR-002](adr-002-desktop-offhours-and-multiarch.md)

**Notation.** `#N` is an issue or PR in this repository. `old#N` is an issue or PR in the standalone garimpo repository, `lorenzolfm/garimpo` when this ADR was written and `lorenzolfm/garimpo-old` since the rename. Now that the GitHub repos are renamed (§3.2), a link written as `lorenzolfm/garimpo#N` before the rename resolves to *this* repository's issue N, so this document does not use that form for the old repo.

Every claim about the old repo below was checked against `lorenzolfm/garimpo` at `origin/main` = `37a48d5` (old#41, 2026-12-12). Every claim about this repo was checked against branch `rename-garimpo` (#32) at `1b6d189`. The sections below describe that snapshot. They are not kept up to date. What has landed on `main` since then:

**Implementation status (2026-12-13, `main` = `168507b`).**

- Done: #32 merged, including the §5.4 leftovers (`GARIMPO_*` env vars, the dev database string). #35 (#12) landed the schema along the lines of §7.2: `job_kind` has `fuzz` / `mutation`, `job_state` has `stopping` / `crashed` / `incomplete` / `preempted`, and `projects.default_branch`, `jobs.target_id` and `jobs.summary_json` exist. #56 (#30) ported `scheduler`, `artifacts`, `project_config`, `runner`, `nix/runner-entrypoint.nix`, the two-pass `dev mutants`, multi-file `handlers/build.rs`, the `ast-grep` rule and `docs/design/002`–`006`.
- Diverges from §7.3: `main` has both #12's `ControlService` and the old `ProjectsService` / `RunsService`, and the two overlap (`TriggerRun`, `CancelRun`, `ListRuns`, `GetRun`; `ListProjects` vs `ListDomainProjects`). §7.3's "keep one set" is still open.
- Done (2026-12-13): the GitHub repo rename, §3.2 steps 2–4. The old repo is `lorenzolfm/garimpo-old` (lorenzolfm/homelab#572), this repo is `lorenzolfm/garimpo` (lorenzolfm/homelab#573), and #86 pointed the crate, flake, workflow and doc links at the new name.
- Not started: porting the admin sign-in UI (§5.1 `frontend/`, #17), the homelab cutover (§9 steps 3–4), the GHCR step (§3.2 step 5), and #31.

---

## 1. Context

### 1.1 Two products from one scaffold

Both repositories were bootstrapped from `lorenzolfm/scaffold` (the old one at scaffold `f6ce73c`, per its `docs/design/001-foundations.md`) and carry the same base: Postgres `SERIALIZABLE` runtime, transactional outbox, leader election, distributed crons, `LISTEN`/`NOTIFY` watches, the admin gRPC service, the security crates, OpenTelemetry, a Nix flake with `dev` CLI and `ast-grep` rules, and a SvelteKit BFF.

`diff -r` between the two checkouts:

| Scaffold crate | Result |
| --- | --- |
| `seal`, `blind_index`, `telemetry`, `password`, `totp`, `webauthn`, `stop`, `keytext` | Byte-identical. |
| `database_runtime` | Differs only in two test strings (database name `ci` vs `garimpo` in `src/testing.rs`). |
| `features` | Admin modules differ only in renamed strings and rustfmt line breaks. `admins.rs` test `TRUNCATE` also lists the old domain tables. |
| `database` | Old repo adds domain types and schema (see §5). Scaffold code otherwise identical. |
| `handlers` | Old repo's `build.rs` compiles several `.proto` files per package; `grpc.rs` adds `UNIMPLEMENTED` stubs for the domain services. |
| root crate (`src/`, `tests/`), `fuzz` | Renamed strings and rustfmt line breaks only. |
| `proto/garimpo/admin/v1/admin.proto` | Identical. |
| `migrations/..._baseline/up.sql` | Identical (after #32's `1b6d189` fixed the `admin_method` regex). |

None of the old repo's post-bootstrap commits changed a scaffold Rust crate. The fixes that exist only in the old repo sit outside the Rust crates: the `dev mutants` command, the admin web UI, an `ast-grep` rule's file list, and a multi-file proto build. §5 lists them.

### 1.2 What each repo has today

**Old `garimpo`** (13 merged PRs, old#20–old#41): pure, well-tested domain crates `scheduler`, `artifacts`, `project_config` and `runner`; a domain migration (`projects`, `targets`, `slots`, `runs`, `run_targets`, `run_artifacts`); `ProjectsService`, `SlotsService` and `RunsService` protos whose handlers all return `UNIMPLEMENTED`; the full admin sign-in UI (password, passkeys, TOTP); a 1,234-line job entrypoint wrapper (`nix/runner-entrypoint.nix`); and GitHub Actions workflows. It is **deployed** on homelab-2: `lorenzolfm/homelab#519` (merged 2026-12-12) added `apps/garimpo/` and `argocd/apps/garimpo.yaml`, with images `ghcr.io/lorenzolfm/garimpo:sha-20cf773…` and `garimpo-web:sha-20cf773…`, a `garimpo` Postgres database, a `garimpo-data` hostPath PV at `/mnt/data/garimpo`, and a `tailscale-garimpo` ingress. That deployed commit (old#22) predates the domain migration (old#27), so the deployed database holds only the baseline schema and no domain data.

**This repo**: the bootstrap (#11 / #23) plus a `garimpo-worker` that only prints machine info. No domain schema yet (#12 is open). No GitHub Actions; CI is meant to be this product itself (#28).

### 1.3 Duplicated work

The two backlogs already overlap:

- **Webhook ingress.** old#39 (closing old#31) built a constant-time HMAC-SHA256 `X-Hub-Signature-256` verifier and a push/PR trigger matcher in `project_config::webhook`. #15 and #27 specify the same verifier for `POST /webhooks/github`. old#34 would have mounted the endpoint a second time.
- **Admin web auth.** old PR #26 (closing old#7) added ~3,700 lines of SvelteKit login, passkey, TOTP and session handling. #17 asks for the same thing ("same pattern as `garimpo`"). This repo's `frontend/` has none of it.
- **Schema.** Old `projects` / `runs` vs #12's `projects` / `runs` / `jobs`, both written in the same style.
- **Isolated execution.** The old `runner` crate (K8s `batch/v1` Job with zero egress) vs #22 §2.
- **Artifacts.** The old `artifacts` crate (corpus, crashes, `cargo-mutants` reports) vs #22 §3.
- **Deployment.** `apps/garimpo/` is live on homelab-2. #25 plans a second app, `apps/ci/`, with its own Postgres tenant and tailnet host on the same node.

One maintainer and one homelab node cannot keep two control planes, two UIs and two deployments in step.

---

## 2. Decision

1. **This repository is `garimpo`.** #32 renames the server crate and binary to `garimpo`, the worker to `garimpo-worker`, the web app to `garimpo-web`, and the proto packages to `garimpo.v1` / `garimpo.admin.v1`.
2. **Fuzzing and mutation testing become batch workloads** of this product: the same scheduler, `runs` / `jobs` tables, worker fleet, UI and deployment as PR CI. Exactly three images: `.#image`, `.#workerImage`, `.#webImage`.
3. **The old repository is frozen now.** No new PRs merge into it. Its domain code is ported here (#30), not rewritten. Then it is retired and archived (#31).
4. **The pure crates move as they are.** `scheduler`, `artifacts` and `project_config` have no I/O and large test suites. They move with their tests and are adapted at the seams, not redesigned.
5. **Where the two designs disagree, this repo's issues win**, with the exceptions recorded in §4 and §6. The pull-based worker (#13) replaces the old "control plane submits K8s Jobs" model. #12's `runs` / `jobs` replace `runs` / `run_targets`.

---

## 3. Naming

### 3.1 Names before and after

| Thing | This repo before #32 | Old `garimpo` | After |
| --- | --- | --- | --- |
| GitHub repo | `ci` (private) | `garimpo` (public) | `lorenzolfm/garimpo` (see §3.2) |
| Server crate / binary | `ci-server` | `garimpo` | `garimpo` |
| Worker | `ci-worker` | none | `garimpo-worker` |
| Web | `ci-web` | `garimpo-web` | `garimpo-web` |
| Proto packages | `ci.v1`, `ci.admin.v1` | `garimpo.v1`, `garimpo.admin.v1` | `garimpo.v1`, `garimpo.admin.v1` |
| Images | `ci-*` (planned, #24) | `garimpo`, `garimpo-web` (exist, see §3.2) | `garimpo`, `garimpo-worker`, `garimpo-web` |
| Repo config file | `ci.toml` (#14) | `garimpo.toml` | `garimpo.toml` (#14's schema plus batch targets, §4.1) |
| Build commit env | `CI_COMMIT` | `GARIMPO_COMMIT` | `GARIMPO_COMMIT`. Still `CI_COMMIT` in `flake.nix` and `features/src/admin_logs.rs` on `rename-garimpo`. |
| BFF env | `CI_GRPC_URL`, `CI_ADMIN_GRPC_URL` | `GARIMPO_GRPC_URL`, `GARIMPO_ADMIN_GRPC_URL` | `GARIMPO_*`. Still `CI_*` in `frontend/src/lib/server/grpc.ts` on `rename-garimpo`. |
| Job container env | none | `GARIMPO_RUN_ID`, `GARIMPO_KIND`, … (design 006) | Unchanged |
| Job pod labels | none | `app: garimpo-job`, `app.kubernetes.io/managed-by: garimpo`, `garimpo.io/*` | Unchanged |
| Homelab app | `apps/ci/` (planned, #25) | `apps/garimpo/` (deployed) | `apps/garimpo/`, replaced in place (§9) |
| Postgres database | `ci` tenant (planned) | `garimpo` (exists, baseline only) | `garimpo`, dropped and recreated (§7.1) |
| Tailnet host | `ci.<tailnet>` (planned) | `tailscale-garimpo` | `garimpo.<tailnet>` |

Because the old product was already called `garimpo`, the rename removes translation work: the proto package, config file name, job env contract and pod labels from the old repo all fit without changes.

### 3.2 GitHub repo and GHCR steps (steps 2–4 done 2026-12-13; steps 5–6 pending)

1. Freeze the old repo: no merges (from today).
2. **Done** (lorenzolfm/homelab#572). Rename `lorenzolfm/garimpo` to the holding name `lorenzolfm/garimpo-old`. GitHub adds a redirect from the old name.
3. **Done** (lorenzolfm/homelab#573). Rename the private repository to `lorenzolfm/garimpo`. It
   replaces the redirect from step 2, and GitHub redirects the former name to it.
4. **Done** (#86). Update `repository` in `Cargo.toml` and `worker/Cargo.toml`, the flake
   `meta.homepage` values, and repository links in docs.
5. GHCR: packages `garimpo` and `garimpo-web` already exist. They are private, have 13 versions each, and are linked to the old repo's ID. Pushes from the renamed repo would land in packages it does not own. Once homelab-2 no longer pulls them (§9), delete both packages so #24 recreates them linked to this repo. The other option is to grant this repo write access in each package's settings. Deleting is simpler, and the old versions have no value.
6. After #31: point the old README at this repo and archive it.

Consequences to expect:

- The name `lorenzolfm/garimpo` moves from a public repo to a private one. Anyone holding a link to the old public repo gets a 404 instead of a redirect. (Update: this repository has been public since 2026-12-22, so the link opens it.)
- After step 3, text such as `garimpo#13` or `lorenzolfm/garimpo/issues/13` in commit messages, the old repo's docs, and this repo's issue bodies (#29 mentions `garimpo#39`) points at this repo's issue 13. Rewrite such links to the holding name, or accept that they are wrong.

---

## 4. Concept Mapping

Each old concept, where it lives in the old code, and where it goes here. "No home" means no open issue in this repo covers it today.

| Old `garimpo` concept | Old location | Home here | Notes |
| --- | --- | --- | --- |
| Project (`slug`, `repo_url`, `default_branch`, `config_toml`, `archived_at`) | `projects` table, `ProjectsService` | `projects` (#12) | #12 keys projects by GitHub repo and installation. Add `default_branch` (batch runs need a commit to pin). Use one of `archived_at` / `enabled`, not both. |
| `garimpo.toml` `[project]` block | `project_config::schema::ProjectMetadata` | Dropped | The GitHub App registration (#12, #15) supplies owner, repo and default branch. |
| `[[fuzz_targets]]`, `[[mutation_targets]]` | `project_config::{schema,validate}` | Batch targets in the repo's `garimpo.toml` (#14) plus a `targets` table (#12) | Merge into #14's parser so one file holds `[nix]`, `[[steps]]` and the batch targets. Keep `deny_unknown_fields`, the 256 KiB cap and the collect-all-errors validation. |
| Config import (`ImportProjectConfig`, hybrid sync) | old design 004 §1 | Sync on push to the default branch through `/webhooks/github` (#27), plus a manual "re-sync" in the UI (#17) | This keeps old design 004's rule that scheduling never fetches from git. The CI path (#14) still reads the file at the run's commit. |
| `[triggers]` (`on_push`, `on_pull_request`, `branches`) and `evaluate_trigger` | `project_config::webhook` | #14 per-step `when` and #15's trust gate | Batch targets run on schedule. Push/PR checks are steps. |
| Webhook HMAC verifier | `project_config::webhook::verify_github_signature` (old#39) | `/webhooks/github` (#27, #15) | One implementation. Reuse the verifier as is. The payload parser lacks what #27 requires: `sender.login`, `pull_request.head.repo.id`, and `X-GitHub-Delivery` dedup. Extend it, and move it out of `project_config`. |
| Capacity unit (exclusive slice with CPU/memory budget) | `scheduler::CapacityUnit`, `slots.capacity_unit` | A worker (#13) with `max_concurrency` and advertised resources (#16) | On homelab-2 the old default budget (2 jobs, 6000m CPU, 8 GiB; old design 005 §1) becomes that worker's batch limits. |
| Slots and booking (`[starts_at, ends_at)` per project and kind, no overlap per capacity unit) | `scheduler::booking`, `slots` table, `slots_no_overlap` trigger, `SlotsService` | Batch windows (#22 §1, ADR-002's off-hours window) | Per-project booking is not carried over. See §6. |
| Idle fill (`idle_eligible`, `plan_tick_with_idle`) | `scheduler::planner` | Idle batch class (#22 §1) | Same semantics: a batch job yields when higher-priority work arrives. |
| Tick planner (`StartSlot`, `RequestGracefulStop`, `ForceKill`, grace period) | `scheduler::planner::plan_tick` | Batch side of #16, with preemption by #13 | Keep the crate as the batch planner. #16's interactive matcher stays separate. |
| Fuzz budget split and crash redistribution | `scheduler::budget` | #22 §1 | Keep. Applies when one batch run covers several fuzz targets. |
| Run (one project, one kind, pinned commit) | `runs` table, `RunsService` | `runs` (#12) | A batch run is a run with a batch trigger (`schedule`, `idle`, `manual`). |
| Run target (per-target status, elapsed, summary) | `run_targets` | `jobs` (#12), one job per target | `jobs.kind` gains `fuzz` and `mutation`. |
| States `stopping`, `crashed` (fuzz only), `incomplete` (mutation only), `preempted` | `run_status`, `run_target_status` enums and CHECKs | No home in #12's state lists | Add them to #12's job states, with the old CHECKs that tie `crashed` to fuzz and `incomplete` to mutation. See §7.2. |
| `k8s_job_name` | `runs` column | Worker-local | The server tracks `worker_id` and `lease_id`. The K8s Job name belongs to the worker. |
| Artifacts (crash, corpus summary, mutation report, log; SHA-256; ack) | `run_artifacts`, `artifacts::layout` | Corpus/crash store (#22 §3) | `log` artifacts become `job_log_chunks` (#12). |
| Crash acknowledgment | `AcknowledgeCrash`, `acknowledged_at`, partial index on unacknowledged crashes | No home | #22 §4 lists crashes but not acknowledgment. Add it to #22. |
| `WatchRuns` over `LISTEN`/`NOTIFY` | `RunsService.WatchRuns` | `WatchRun` (#12), SSE (#18) | — |
| `Runner` trait, `K8sClient` (hand-written on `hyper` + `rustls`, no `kube` crate), Job manifest invariants | `runner::{spec,k8s_client,k8s_manifest}` | Zero-egress sandbox backend in `garimpo-worker` (#22 §2) | Moves from the server to the worker. The `batch/jobs` RBAC moves to the worker's ServiceAccount. |
| `LocalRunner` | `runner::local` | Dev and test backend for `garimpo-worker` | Not isolated (old design 005 §5). `podman --network=none` (#22 §2) is new work. |
| Job-pod `NetworkPolicy` that denies everything | `deploy/homelab/netpol.yaml` (`garimpo-job-deny`) | #22 §2, homelab manifests (#25 / #31) | Keep the `allow-dns-egress` exclusion for `app: garimpo-job`. |
| Storage layout `/data/projects/<slug>/{corpus,crashes,reports,logs}` | `artifacts::layout`, old design 003 | #22 §3 | The old design shares one RWO PVC between the control plane and job pods. With remote workers, the server owns the store and workers move corpora as #22 §3 describes. The K8s backend on homelab-2 can keep a local corpus cache. |
| libFuzzer output parsing, crash kinds, crash file names | `artifacts::libfuzzer` | #22 §3 crash capture | Same crash name format as #22: `<target>-<commit>-<kind>-<sha256>`. |
| `cargo-mutants` `outcomes.json` parsing and run-to-run diff | `artifacts::mutants` | #22 §3 outcome ingestion | — |
| Corpus minimization (`-merge=1` into staging, atomic swap) | `artifacts::corpus`, `runner::corpus_merge` | Worker-side pre-fuzz minimization (#905, `worker::corpus_merge`) | Implemented: runs under a per-target corpus lock inside the target's slot and batch limits, with crash-safe backup-and-rename swap and startup/pre-run recovery. |
| Retention (logs 30 days, reports 90 days or the last 20, never prune unacknowledged crashes or corpora, optional byte budget) | `artifacts::retention` | No home | #12 caps log bytes per job but sets no age limit. Needs an issue (§8). |
| Crash reproducer: command, hex/base64, GitHub issue body, Rust `#[test]` snippet | `artifacts::report` (old#41) | Partly #22 §3/§4 | #22 has downloads and optional issue filing. The viewer and templates are old#35, which moves here. |
| Job entrypoint `garimpo-job-run` (`/data` layout, crash hashing, SIGTERM forwarding, exit 64 on bad env) | `nix/runner-entrypoint.nix`, `.#runnerEntrypoint`, old design 006 | No home | #30 lists four crates and leaves this out. Add it to #30. It is a flake package, so the "three images" rule still holds. |
| Per-target OCI image built by the project's flake | `targets.image`, old design 004 §2 | #22 §2 (Nix-built targets and digest-pinned OCI images) | — |
| Admin web UI (login, passkeys, TOTP, password, session hooks) | `frontend/src/{hooks.server.ts,lib/server/auth.ts,lib/webauthn.ts,routes/{login,logout,admin}}` | #17 "Auth & Shell" | Port it. #25's acceptance ("sign in as admin with a passkey") needs it. |
| Homelab manifests | `deploy/homelab/*`, `lorenzolfm/homelab` `apps/garimpo/` | #25, #31 | §9. |
| GitHub Actions (`ci.yml`, sharded `mutants`, weekly `fuzz.yml`, `security.yml`) | `.github/workflows/` | Dropped | This repo dogfoods itself (#28). |

---

## 5. Port Plan, Crate by Crate

### 5.1 Scaffold crates: one copy, this repo's

| Crate / area | Action | Diff result and fixes to bring over |
| --- | --- | --- |
| `seal`, `blind_index`, `telemetry`, `password`, `totp`, `webauthn`, `stop`, `keytext` | Keep this repo's copy, drop the old one | Identical. Nothing to bring over. |
| `database_runtime` | Keep this repo's | Two test strings only. Nothing to bring over. |
| `features` | Keep this repo's | Rename and formatting only. The `TRUNCATE` list in `admins.rs` grows with the domain tables when they land. |
| `database` | Keep this repo's, merge the old domain types in with #12 | Old adds `types/{commit,enums,path,slug}.rs`, `Sha256Digest`, Diesel `ToSql`/`FromSql` for `NonEmptyText`, `Ord`/`Hash` on ID types, and moves `Commit` from `queries::admin_logs` to `types`. `tests/domain_schema.rs` (735 lines) and the `project_slug` property test in `tests/domains.rs` come with the schema. |
| `handlers` | Keep this repo's, merge `build.rs` | **Old-only fix:** `build.rs` takes a list of files per proto package (`files: &[&str]`). Needed as soon as `garimpo.v1` spans more than one file. Drop the old `UNIMPLEMENTED` stubs and the `dead_code` expectation in `whole.rs`. |
| Root crate, `tests/`, `fuzz` | Keep this repo's | Rename and formatting only. |
| `frontend/` | Keep this repo's `grpc.ts`, port the old auth on top | **Old-only fix:** all of the admin sign-in UI (old PR #26). Keep this repo's `parseEndpoint` in `grpc.ts`: it refuses a missing URL in production, where the old copy silently falls back to `127.0.0.1`. The old `proto.sh` uses `long_type_number`; this repo uses `long_type_bigint`. Ported code must use `bigint`. |
| `nix/dev/commands/mutants.nix`, `.cargo/mutants.toml` | Bring over the old version | **Old-only fix:** two-pass `dev mutants`. Pass 1 runs with `--test-workspace=false`. If it exits 2, pass 2 re-tests the missed and timed-out mutants against the packages that depend on the mutated one (computed from `cargo metadata` and `outcomes.json`). Shard-aware. Old `.cargo/mutants.toml` sets `test_workspace = false` to match. Written to cut the 90-minute `mutants` timeouts in #3. |
| `.config/ast-grep/rules/no-outside-calls.yml` | Merge | **Old-only:** checks `artifacts/src/**` and `project_config/src/**`, and allows `artifacts`, `project_config` and `toml` as path roots. |
| `flake.nix` | Keep this repo's, add the old outputs | This repo is ahead: `checks.test`, the shared `checkImage` helper, `workerImage`, and exclusions for `prototypes/` and `scripts/`. Add `packages.runnerEntrypoint`, `checks.runnerEntrypoint`, and `./examples` in the cargo filesets. |
| `nix/test-postgres.nix` | Keep this repo's | `max_connections` is 8000 here and 4000 there. |
| `deny.toml`, `clippy.toml` | Keep | Identical. |
| `[workspace.dependencies]` | Add | `bytes`, `http-body-util`, `hyper`, `hyper-util`, `rustls`, `rustls-pki-types`, `tokio-rustls` (for `runner`), `toml` (for `project_config`), and the domain crates as path dependencies. Reconcile `Cargo.lock`. |
| `.github/workflows/` | Drop | — |

### 5.2 Domain crates: move in

| Crate | Size (src / tests, lines) | Consumer here | Action |
| --- | --- | --- | --- |
| `scheduler` | 1,452 / 1,568 | `garimpo` (server) | Keep. Retire `can_book` and the booking types once windows replace slots (§6), or keep them for windows if they fit. |
| `artifacts` | 3,189 / 3,040 | server and worker | Keep as is. |
| `project_config` | 1,885 / 2,118 | server (sync), worker (#14) | Merge with #14's config parser into one crate for `garimpo.toml`. Move `webhook` out to the #27 code. |
| `runner` | 3,260 / 1,330 | `garimpo-worker` | Keep. The worker calls `Runner::{submit,poll,cancel,read_logs}` for leased batch jobs. |

Also move:

- `nix/runner-entrypoint.nix` (1,234 lines) → `nix/`, and export it from the flake (§5.1).
- `examples/elo-garimpo.toml` → test fixture. Drop its `[project]` block when the schemas merge.
- `docs/design/002`–`006` → `docs/design/` with a header line pointing to this ADR. Drop `001-foundations.md`; this repo's README and #11 cover it. Use `docs/deploy-homelab.md` as input to #25, then drop it.
- `deploy/homelab/*` is not copied. It is input to the homelab manifests (§9).

History: #30 allows `git filter-repo` or a single import commit. A squashed import commit with the old SHA (`37a48d5`) in its message is enough. The old repo stays readable once archived.

### 5.3 Port order

1. Workspace plumbing: `handlers/build.rs` multi-file support, `ast-grep` rule, workspace dependencies, two-pass `dev mutants`.
2. The pure crates `scheduler`, `artifacts`, `project_config` with their tests. They have no server or schema dependency, so they land first.
3. `runner` with `LocalRunner` tests, and `nix/runner-entrypoint.nix`.
4. Schema and proto, together with #12 (§7).
5. Wiring: server batch crons and worker backends (#30), then the UI (#17, #18, #22 §4).

### 5.4 Rename leftovers on `rename-garimpo`

These belong to #32, not to this ADR. `1b6d189` fixed the `admin_method` regex in the baseline migration (it still read `^/ci\.admin\.v1…`) and the rustfmt and line-width failures. Still left at `1b6d189`:

- `CI_COMMIT` (`flake.nix`, `features/src/admin_logs.rs`) and `CI_GRPC_URL` / `CI_ADMIN_GRPC_URL` (`frontend/src/lib/server/grpc.ts`), see §3.1. The homelab `apps/garimpo/` manifests use the `GARIMPO_*` names.
- The database name `ci` in two `database_runtime/src/testing.rs` test strings.

---

## 6. Scheduling Model: Slots Become Windows

The old model books a capacity unit for one project and kind over a fixed `[starts_at, ends_at)` (old design 002). Every v1 run needs a booking. Idle fill is a hook that is not enabled.

Here, the scheduler serves PR CI first (#16), and batch work fills off-hours windows and idle capacity (#22 §1, ADR-002). Per-project manual booking does not fit that, so:

- **Dropped:** the `slots` table, `SlotsService`, the booking calendar (old#18), and `runs.slot_id`.
- **Replaced by:** batch windows, configured per worker or label (for example homelab-2 every night, and the desktop 00:30–07:00 per ADR-002). Batch jobs lease only inside a window or when the worker is idle. They yield to interactive jobs through #13's preemption.
- **Kept from `scheduler`:** the graceful-stop protocol (`stopping` → flush → `ForceKill` at the window end or after the grace period), the fuzz budget split and crash redistribution, and `plan_tick_with_idle`'s rule of never starting idle work inside an upcoming window's grace period.
- **Kept from the old run semantics:** fuzz runs end at their time budget. A mutation run that reaches the window end ends `incomplete` and keeps `tested / total`. It does not push back the next window.
- **Manual runs:** "Run now" for a batch target (#26 style) with an explicit time budget replaces one-off booking.

Open question for #22: does the window budget belong to the worker (capacity) or to the project (fairness between projects in one night)? The old code answers "project" through booking. #22 should decide before the schema lands.

---

## 7. Schema and Proto Merge Plan

### 7.1 No data migration

Neither repo has production data. The old `garimpo` database on homelab-2 was migrated by the `sha-20cf773` image, which predates the domain migration. It holds only the baseline schema and test admin accounts. Drop and recreate it at cutover (§9) rather than reasoning about which migration versions it has recorded. The old `2026-12-12-130000-0000_domain` migration is not copied. Its contents go into #12's migration, renamed to #12's model.

### 7.2 Table by table

| Old table / object | Becomes | Changes |
| --- | --- | --- |
| Domains `project_slug`, `target_name`, `artifact_relative_path` | Kept | `capacity_unit` is dropped with slots. |
| Enums `test_kind`, `run_status`, `run_target_status`, `artifact_kind` | Folded into #12's enums | `test_kind` values join `jobs.kind`. The terminal states `crashed`, `incomplete` and `preempted`, and the non-terminal `stopping`, join #12's job states. Keep the old CHECKs: `crashed` only for fuzz, `incomplete` only for mutation. A run's state derives from its jobs as in #12. |
| `projects` | #12 `projects` | Add `default_branch`. Store the synced `garimpo.toml` snapshot (#12 has `config_override_toml`, which is a different thing). One of `archived_at` / `enabled`. |
| `targets` | `targets` (or `batch_targets`) under #12 `projects` | Keep `UNIQUE (project_id, name)`, the resource columns, and `enabled` (disable on removal, never delete). `image` becomes nullable for Nix-built targets (#22 §2). |
| `slots`, `slots_no_overlap` | Dropped | §6. |
| `runs` | #12 `runs` | Drop `slot_id`, `k8s_job_name` and per-run `kind`. Keep the old timestamp-ordering CHECK style (`started_at >= created_at`, etc.) in #12's version. |
| `run_targets` | #12 `jobs` | Add `target_id` (nullable: CI jobs have none) and `summary_json` (libFuzzer stats, mutant counts). Port `run_targets_match_run_and_target` as a constraint trigger tying a job's target to its run's project. |
| `run_artifacts` | `job_artifacts`, keyed by `job_id` | Keep `kind`, `relative_path`, `size_bytes`, `sha256`, `metadata_json`, `acknowledged_at`, and the CHECK that only crashes can be acknowledged. Drop the `log` kind (logs live in `job_log_chunks`). Keep the partial index on unacknowledged crashes. |
| Triggers `runs_keep_targets_aligned`, `targets_keep_runs_aligned` | Ported against `jobs` | Same invariant. |

### 7.3 Proto

#32 made both repos use `garimpo.v1`, so the old files can be copied without changing the package. Names collide with #12's planned `ControlService` (`ListProjects`, `ListRuns`, `GetRun`, `TriggerRun`, `CancelRun`, and messages `Project` / `Run`). Keep one set:

- Split #12's `ControlService` into per-resource services, following the old files: `ProjectsService`, `RunsService`, and a `WorkersService` for the fleet RPCs. `handlers/build.rs` with multi-file support (§5.1) makes that a file layout choice.
- `ProjectsService`: keep `ListProjects`, `GetProject` (`oneof lookup { public_id, slug }`), `ArchiveProject`, `SetTargetEnabled`. Replace `UpsertProject` / `ImportProjectConfig` with #12's GitHub-backed `UpsertProject` plus a config re-sync RPC.
- `RunsService`: keep `ListArtifacts`, `AcknowledgeCrash`, and the `Choice` filter messages. `WatchRuns` merges with #12's `WatchRun`.
- `SlotsService`: dropped. Window configuration RPCs come with #22.
- `TestKind` / `TestKindChoice` become the job-kind enum.

---

## 8. Open Issues in the Old Repo

All 11 open issues in `lorenzolfm/garimpo` (`gh issue list --state open`, 2026-12-12). "Close → #N" means the issue is covered here and can be closed with a link. "Move here" means nothing here covers it yet, so a new issue is needed in this repo. This ADR does not close, edit or open any issue.

| Old issue | Title | Maps to | Action |
| --- | --- | --- | --- |
| old#13 | Projects and Targets backend feature, queries, and gRPC handlers | #12 (schema, proto), #30 (`project_config` port) | Close → #12 |
| old#14 | Slots and Booking backend feature, queries, and gRPC handlers | #22 §1 (windows replace booking, §6) | Close → #22 |
| old#15 | Runs and Artifacts backend feature, queries, and gRPC handlers | #12 (runs/jobs, `WatchRun`), #22 §3 (artifacts) | Close → #12, and add `AcknowledgeCrash` to #22 |
| old#16 | Background scheduler cron and outbox job-dispatch loop | #16 (scheduler, reaper), #22 §1, #30 (server crons) | Close → #16. Its `artifact-retention` cron has no home: see the last row. |
| old#17 | Frontend Projects and Targets catalog and `garimpo.toml` import UI | #17 (Projects config) | Close → #17 |
| old#18 | Frontend Schedule and Slot Booking calendar UI | #22 §4 (schedule / window editor) | Close → #22 |
| old#19 | Frontend Dashboard and Runs, Crashes, and Mutation Report Inspector UI | #18 (runs), #22 §4 (Fuzzing & Mutants tab) | Close → #22 |
| old#33 | End-to-end integration test suite (Projects, Slots, Runs, LocalRunner, WatchRuns) | #30 acceptance (end-to-end zero-network slice), #22 acceptance | Close → #30 |
| old#34 | HTTP GitHub webhook endpoint and automatic push/PR run dispatch | #27, #15 | Close → #27 (one implementation, reusing the old verifier) |
| old#35 | Frontend crash reproducer download, inline hex/base64 viewer, and GitHub issue copy UI | Partly #22 §4 (download only) | **Move here.** The backend (`artifacts::report`) is already written. |
| old#36 | Corpus minimization cron and automated libFuzzer `-merge=1` job dispatch | #905 (`worker::corpus_merge`, `artifacts::corpus`, `runner::corpus_merge`) | **Done (#905).** Runs pre-fuzz on the worker that owns `batch.data_dir` with per-target locking, bounded non-failing corpus scans, crash-safe swap/recovery, and slot-bounded `-merge=1` execution. |
| (no old issue) | Artifact retention cron (`artifacts::retention`) | None | **New issue here**, or fold into the old#36 move as "corpus and artifact maintenance". |

Issue bodies here that still describe garimpo as a separate service and need rewording (not done by this ADR): #3, #20 (drop garimpo from the onboarding list; its comment already says so), #22 ("absorbing `garimpo`"), #29 itself (file name `adr-003-absorb-garimpo.md`), and #30 (add `nix/runner-entrypoint.nix`, `dev mutants`, the frontend auth and `handlers/build.rs` to its scope).

---

## 9. Cutover Order

1. **Now:** freeze the old repo. Merge #32 (and the §5.4 leftovers). Merge this ADR.
2. **#30, steps 1–3 of §5.3:** the pure crates, `runner` and the entrypoint land here. Nothing is deployed yet.
3. **#25 replaces `apps/garimpo/` in place** in `lorenzolfm/homelab`. Do not add `apps/ci/`. Drop and recreate the `garimpo` database. Seal fresh keys (#25 already requires that). Move the `batch/jobs` Role from the server's ServiceAccount to the worker's. Keep the `garimpo-data` PV only if the worker's K8s backend uses it as a corpus cache. Otherwise delete it and `/mnt/data/garimpo`.
4. **GHCR:** once homelab-2 runs images built from this repo, delete the old `garimpo` and `garimpo-web` packages (§3.2 step 5) before #24's first push, or grant this repo access.
5. **GitHub repo rename** (§3.2 steps 2–4). Done 2026-12-13.
6. **#31:** nightly fuzz and mutants for `scaffold`, `serialmint` and `elo` run here for 7 nights. Then remove the per-repo `fuzz.yml` / heavy `mutants` jobs, and the homelab `apps/elo-fuzz` CronJob (01:00 nightly, `ghcr.io/lorenzolfm/elo-fuzz:main`), which this replaces. Archive the old repo.

---

## 10. Consequences

**Gains**

- One scheduler, one schema, one UI, one deployment and one Postgres tenant on homelab-2.
- About 9,800 lines of tested pure Rust (`scheduler`, `artifacts`, `project_config`, `runner`) and ~3,700 lines of admin UI arrive already written. #17, #22 and #27 shrink accordingly.
- The webhook verifier, the job-pod security invariants, and the crash-name format each have one owner.

**Costs and risks**

- **Push vs pull execution.** The old `runner` assumes the control plane creates K8s Jobs and shares a PVC with them. Here the worker leases jobs (#13) and may run on another machine. The K8s backend moves into `garimpo-worker`, which then needs namespace-scoped `jobs` RBAC. The worker's own pod must stay unreachable from job pods; the deny-all job `NetworkPolicy` covers that. Corpus transfer (#22 §3) replaces the shared filesystem. This is the largest adaptation in #30.
- **State model growth.** #12's job state machine gains `stopping`, `crashed`, `incomplete` and `preempted`. Each needs CHECKs and fenced transitions, which #12's acceptance criteria already require for the existing states.
- **Visibility.** The `garimpo` name moves from a public repo to a private one (§3.2). This repository has been public since 2026-12-22.
- **Stale links.** Cross-references to `garimpo#N` written before the rename resolve to the wrong repo afterwards (§3.2).

**Exit hatch.** The pure crates have no dependency on this repo's server. If batch work ever needs to split off again, `scheduler`, `artifacts` and `runner` can move out with it, as they are moving in now.
