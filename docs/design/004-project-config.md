> Historical design note imported from standalone `garimpo` (`37a48d5`). See ADR-003 (#29 / #34) for how this maps into the unified `garimpo` platform.

# Project Registration and `garimpo.toml` Schema

Records how projects declare their fuzzing and mutation-testing targets for `garimpo` (resolves
issue #3, implemented in issue #10).

## 1. Where a Project's Config Lives: Hybrid Registration Model

`garimpo` uses a **hybrid registration model**:

- **Source of truth in git (`garimpo.toml`):** Each onboarded repository keeps a declarative
  `garimpo.toml` manifest at its root, version-controlled alongside the code and reviewed in the
  same pull requests that add or modify fuzz and mutation targets.
- **Automatic and explicit sync into Postgres:** `garimpo` automatically fetches and syncs
  `garimpo.toml` from each project's `default_branch` through the GitHub App (`contents: read`,
  repo-scoped) whenever a trusted push lands on `default_branch` via `/webhooks/github`, at startup
  for projects that never synced or whose last sync failed, or when a new unsynced project is added.
  Syncs run through a serial `Prepared` outbox handler that fetches the live `default_branch` tip and
  checks its outbox lease atomically before writing, so out-of-order webhook deliveries cannot store
  an older file. Operators (or a repository's CI workflow) can also sync `garimpo.toml` explicitly via
  `garimpo.v1.ProjectsService.SyncProjectConfig`. In both paths, the backend parses and strictly
  validates the manifest using the `project_config` crate and atomically upserts the project's
  `synced_config_toml` and target rows inside one `SERIALIZABLE` Postgres transaction. Invalid or
  missing manifests keep any previously synced configuration intact.
- **History preservation on removal:** Targets removed from `garimpo.toml` are marked disabled on
  sync rather than hard-deleted so historical runs, crashes, and audit logs keep their foreign
  keys intact.

### Why Hybrid Instead of Pure UI or Runtime Git Fetch

- **Pure UI entries** drift away from the codebase whenever fuzz targets are renamed or added,
  lack code review, and cannot be validated in the project's own CI.
- **Runtime git fetching during scheduling** couples the control plane's hot scheduling loop to
  GitHub availability and credentials, violating `garimpo`'s invariant that scheduling decisions
  are purely local to Postgres.
- **Hybrid sync** keeps git as the canonical manifest while keeping scheduling fast, deterministic,
  and offline-capable.

## 2. Build and Execution Environment

`garimpo` executes targets inside **OCI runner images** produced by each project's Nix flake and
CI pipeline (for example, `lorenzolfm/elo` builds `.#elo-fuzz-image` via `nix build` and publishes
`ghcr.io/lorenzolfm/elo-fuzz:main` and `ghcr.io/lorenzolfm/elo-fuzz:sha-<commit>`).

- Every fuzz and mutation target specifies an `image` OCI reference (registry/repository plus tag
  or digest) that the Kubernetes Job runner pulls directly without compiling untrusted code on the
  hot path.
- Targets may also declare an optional `nix_flake_attr` (such as `elo-fuzz-image`) as declarative
  metadata so future versions of `garimpo` can optionally build runner images in-cluster from a
  pinned commit when no prebuilt OCI tag exists.
- Fuzz targets point directly to their compiled binary path inside the image (`binary`, e.g.,
  `/targets/machines`) and optional baked-in seed corpus directory (`seed_corpus_dir`, e.g.,
  `/corpus/machines`). A target can also supply a libFuzzer token dictionary such as
  `dictionary = "/dict/machines.dict"`. Include the file and the updated `garimpo-job-run` in
  the image before enabling it.
- Mutation targets specify `tool` (`cargo_mutants`), optional Cargo `package`, and optional extra
  `scope` arguments passed to the tool.

## 3. Commit Selection

- Every project declares a `default_branch` (typically `main`).
- When an operator books a slot or triggers an ad-hoc run without specifying a revision, `garimpo`
  defaults to `project.default_branch`.
- Any booked slot or manual run may override the revision with a **branch name**, **tag**, **PR
  ref** (e.g., `refs/pull/42/head`), or **pinned full commit SHA**.
- At dispatch time, the control plane resolves the requested ref to an exact commit SHA, records
  it on the run (`runs.commit_sha`), and maps it to the matching image tag (preferring
  `:sha-<commit>` when published, or the configured image reference) so every crash artifact and
  mutation report is tied to an immutable revision.

## 4. Trigger Policy

`garimpo` supports three complementary trigger mechanisms:

1. **Manual booking and ad-hoc runs (always enabled):** Operators reserve time slots on the
   schedule or trigger immediate runs via the UI or gRPC API.
2. **Idle-fill fuzzing eligibility (`idle_eligible`):** Each fuzz target declares
   `idle_eligible = true` or `false` (default `false`). When no booked slot occupies the cluster,
   the background scheduler may dispatch `idle_eligible` targets in preemptible runs that yield
   immediately when a booked slot begins. It never picks a workstation (a worker with
   `ownerBudgets`), which runs batch jobs only from a schedule or a booked slot.
3. **Optional webhook / push trigger opt-in (`[triggers]`):** Projects may optionally include a
   `[triggers]` table (`on_push`, `on_pull_request`, `on_draft_pull_request`, `branches`) that
   defaults to disabled (`on_push = false`, `on_pull_request = false`,
   `on_draft_pull_request = false`). Automated push or PR triggers are strictly opt-in so homelab
   capacity stays predictable. These flags control starting runs only; pushing to `default_branch`
   still syncs `garimpo.toml` even when `on_push = false`.

The operator can also [hold bot pull requests](../gitops-runbook.md#hold-bot-pull-requests) per
project. This setting is in `projects.toml`, so a pull request can't change it.

## 5. `garimpo.toml` Schema Reference

All tables enforce `#[serde(deny_unknown_fields)]` so typos are rejected at import time. The
`project_config` crate performs zero outside I/O (`project_config::parse(&str)`), caps manifest
size at `262_144` bytes (256 KiB), and exposes parsed configs through read-only accessors so
validated invariants cannot be broken after construction.

### `[project]` (required)

| Field | Type | Constraints |
| --- | --- | --- |
| `slug` | `string` | Required. Kebab-case `[a-z0-9-]`, `1..=64` chars, no `--`. |
| `repo_url` | `string` | Required. `https://` URL, valid host/port, no `?`/`#`, `<= 2048` B. |
| `default_branch` | `string` | Required. Git branch, `1..=255` B; no `-` start/`..`/`@{`/`.lock`. |
| `description` | `string` | Optional. Non-blank if present, `<= 512` bytes, no control chars. |

### `[triggers]` (optional)

| Field | Type | Constraints |
| --- | --- | --- |
| `on_push` | `bool` | Optional, defaults to `false`. |
| `on_pull_request` | `bool` | Optional, defaults to `false`. |
| `on_draft_pull_request` | `bool` | Optional, defaults to `false`. Runs CI on draft PRs. |
| `branches` | `list<string>` | Optional, defaults to `[]`. Unique valid branches, max 32. |

When `on_push = true` and `branches` is empty, push triggers apply only to `project.default_branch`.

### `[[triggers.schedules]]` (optional; at most 16)

| Field | Type | Constraints |
| --- | --- | --- |
| `cron` | `string` | Required. 5-field POSIX cron, `<= 128` bytes, at least 5 minutes apart. |
| `name` | `string` | Optional. Unique, non-blank, `<= 64` bytes, no control chars. |
| `branch` | `string` | Optional, defaults to `project.default_branch`. `[A-Za-z0-9._/-]` only. |
| `time_zone` | `string` | Optional, defaults to `UTC`. IANA name that PostgreSQL knows. |

No two entries may share the same `cron`, resolved `branch` and `time_zone`.

A step in `ci.toml` can list names in `when.schedule` to run only on those schedules. The worker
checks them against the `garimpo.toml` of the commit that it runs.

### `[[fuzz_targets]]` (zero or more; at most 128 targets across fuzz + mutation)

| Field | Type | Constraints |
| --- | --- | --- |
| `name` | `string` | Required. `[a-z][a-z0-9_-]*`, `1..=64` chars, unique. |
| `image` | `string` | Required. Valid OCI ref with tag or digest (`<= 512` bytes, no scheme). |
| `binary` | `string` | Required. Absolute container path, `2..=512` bytes, no `..`. |
| `nix_flake_attr` | `string` | Optional. Dot-separated `[A-Za-z0-9_][A-Za-z0-9_-]*` (`<= 256` B). |
| `seed_corpus_dir` | `string` | Optional. Absolute container path, `2..=512` bytes, no `..`. |
| `dictionary` | `string` | Optional. Absolute container file path, `2..=512` bytes, no `..`. |
| `max_len` | `u32` | Optional. LibFuzzer `-max_len` in bytes, `1..=16_777_216`. |
| `timeout_seconds` | `u32` | Optional. LibFuzzer `-timeout` in seconds, `1..=3_600`. |
| `default_duration_seconds` | `u32` | Required. `10..=86_400` seconds. |
| `cpu_millicores` | `u32` | Required. `100..=16_000` millicores. |
| `memory_mib` | `u32` | Required. `64..=16_384` MiB. |
| `ci_slot_weight` | `u32` | Optional. `0..=255` CI slots held while the job runs (see below). |
| `idle_eligible` | `bool` | Optional, defaults to `false`. |
| `stop_on_crash` | `bool` | Optional, defaults to `true`. |

### `[[mutation_targets]]` (zero or more; at most 128 targets across fuzz + mutation)

| Field | Type | Constraints |
| --- | --- | --- |
| `name` | `string` | Required. Same rules as `fuzz_targets.name`; unique. |
| `image` | `string` | Required. Valid OCI image ref with tag or digest (`<= 512` bytes). |
| `nix_flake_attr` | `string` | Optional. Dot-separated `[A-Za-z0-9_][A-Za-z0-9_-]*` (`<= 256` B). |
| `tool` | `string` | Required. `cargo_mutants` or `stryker`. |
| `package` | `string` | Optional (`cargo_mutants` only). Cargo package name (`1..=64` chars). |
| `directory` | `string` | Optional (`stryker` only). Relative repo dir (`<= 256` B, no `..`). |
| `scope` | `list<string>` | Optional, defaults to `[]`. Max 64 non-blank args, `<= 256` bytes. |
| `default_duration_seconds` | `u32` | Required. `10..=86_400` seconds. |
| `default_overrun_policy` | `string` | Required. `kill_at_end`, `allow_overrun`, or `push_next`. |
| `cpu_millicores` | `u32` | Required. `100..=16_000` millicores. |
| `memory_mib` | `u32` | Required. `64..=16_384` MiB. |
| `ci_slot_weight` | `u32` | Optional. `0..=255` CI slots held while the job runs (see below). |

### `[machine_minutes]` (optional)

| Field | Type | Constraints |
| --- | --- | --- |
| `max_increase` | `u32` | Optional, defaults to `10`. `1..=1_440` minutes. |
| `accept_label` | `string` | Optional, defaults to `ci-cost-increase`. `1..=50` characters. |

garimpo reads the table from the synced manifest of the default branch, so a pull request can't
raise its own limit. The label is a decision on GitHub, and GitHub ignores case in label names, so
garimpo does too. [The README](../../README.md#onboarding-a-repository) says what counts.

### CI Slot Weight

A batch job holds CI slots on its worker while it runs, so the worker leases less CI work until
the job ends, however it ends. Without `ci_slot_weight`, the weight is the target's `memory_mib`
above the 1024 MiB batch slot baseline, divided by the worker's `--ci-slot-memory-mib` (default
2048) and rounded up. A 1 GiB fuzz target holds none. The worker caps the weight at
`max_concurrency - 1`, so at least one CI slot always stays free.

### Cross-Field Invariants

- Target names must be unique across the combined set of `fuzz_targets` and `mutation_targets`.
- A manifest must declare at least one target or one `[[triggers.schedules]]` entry, and at most
  `128` total targets across fuzz and mutation entries.
- Semantic validation collects and returns every `ValidationError` found in a single pass inside a
  non-empty `ParseError` so operators can fix all schema issues at once.

## 6. Worked Example: `lorenzolfm/elo`

See [`examples/elo-garimpo.toml`](../../examples/elo-garimpo.toml) for the complete validated
manifest for `lorenzolfm/elo`, covering:

- `[project]` metadata pointing to `https://github.com/lorenzolfm/elo` (`slug = "elo"`,
  `default_branch = "main"`).
- All 7 real `elo` libFuzzer targets (`machines`, `compact_size`, `frame`, `headers`, `version`,
  `block`, `utxo`) packaged in `ghcr.io/lorenzolfm/elo-fuzz:main` (built by flake output
  `elo-fuzz-image`), using their container paths (`/targets/<name>` and `/corpus/<name>`),
  `-max_len = 4096`, and `-timeout = 30` matching `elo/fuzz/session.sh`.
- One `cargo_mutants` target (`elo-mutants`) targeting package `elo` with `allow_overrun` as its
  default overrun policy, a `--jobs 1 -- --test-threads=2` scope, and 2 CPUs and 2,560 MiB
  sized from the measured cargo-mutants peak (#351).
- The `project_config` integration test suite embeds `examples/elo-garimpo.toml` via
  `include_str!` to guarantee the worked example always parses and validates cleanly.
