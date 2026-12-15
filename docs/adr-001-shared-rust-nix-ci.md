# ADR-001: Unified / Shared CI Architecture for Rust + Nix Repositories

- **Status:** Proposed
- **Date:** 2026-12-12
- **Issue:** [lorenzolfm/garimpo#6](https://github.com/lorenzolfm/garimpo/issues/6)
- **Scope:** `elo`, `serialmint`, `garimpo`, `scaffold`, `lune`, `pg-state-machine`, `wt`
- **Related Issues:** `#1` (private billing unblock), `#2` (quick workflow fixes), `#3` (`garimpo` nightly fuzz/mutants), `#4` (runner security policy), `#5` (`homelab-2` self-hosted runners), `#7` (off-hours desktop & `lune` multi-arch)

---

## 1. Context & Hard Constraints

Seven active Rust + Nix repositories under `lorenzolfm` currently maintain **~2,260 lines of copy-pasted `.github/workflows/*.yml`** and **~4,600 lines of `flake.nix` / `nix/*.nix`** across four structural families. Every CI fix — removing `'**/*.rs'` from Nix cache keys, wiring LAN Attic, preventing VM over-fragmentation, hardening fork-PR routing, or bumping pinned GitHub Actions SHAs — must be manually ported across 7+ repositories and drifts immediately.

Any unified CI architecture must satisfy **four hard constraints**:

1. **Homelab-first self-hosting at $0/month marginal cost:**
   - Primary 24/7 execution host is `homelab-2` — a bare-metal amd64 Intel i7 running **Ubuntu/Debian kubeadm Kubernetes** (control-plane node, Argo CD GitOps, Calico `NetworkPolicy`, Pod Security Standards `restricted`, LAN Attic binary cache at `attic.tail174781.ts.net`, and `garimpo`). Crucially, **`homelab-2` is NOT NixOS** (only the Contabo `vps` host runs NixOS).
   - The `nixos` workstation (Ryzen 9 9950X) must remain untouched during work hours.
2. **Strict fork-PR safety:**
   - Self-hosted machines must **never** execute code (or evaluate untrusted Nix expressions) from fork PRs. *(Originally this also required PRs to be authored by `lorenzolfm`; [`#204`](https://github.com/lorenzolfm/garimpo/issues/204) and [`lorenzolfm/homelab#704`](https://github.com/lorenzolfm/homelab/issues/704) dropped the single-actor gate so same-repo bot PRs run on `homelab-2` while Lorenzo is the sole human contributor, with a declared multi-contributor policy tracked in [`#203`](https://github.com/lorenzolfm/garimpo/issues/203).)*
   - Security must be enforced with **defense in depth** (repository approval settings + workflow routing + dispatcher/runner-level validation), not solely in PR-modifiable YAML.
   - External contributors opening fork PRs on public repos (`elo`, `serialmint`, `garimpo`, `lune`, `wt`) should still receive automated CI feedback (via ephemeral GitHub-hosted `ubuntu-latest`).
3. **Full coverage of both pure Nix builds and impure / platform-specific CI steps:**
   - Pure Nix derivations account for ~80% of compute time, but **6 of the 7 repos** require non-Nix or impure CI steps (online `cargo-deny`, git-history `dev lint --against HEAD^1` and append-only migration checks, Docker OCI smoke tests against Postgres/`bitcoind`, GHCR publishing with `GITHUB_TOKEN`, weekly `vulnix` + `nixpkgs` auto-PRs, or macOS/iOS runners).
4. **Verified GitHub platform rules:**
   - **Reusable workflow visibility:** GitHub strictly forbids a **public** repository from calling a reusable workflow stored in a **private** repository. Any reusable workflows shared across public and private repos **must live in a public repository** containing zero private/homelab secrets, IPs, or internal hostnames.
   - **Self-hosted runner pricing:** GitHub's proposed `$0.002/min` self-hosted control-plane fee for private repositories (originally announced for March 2026) was **postponed indefinitely**; self-hosted runners currently remain **$0/min** on both public and private repos. Even so, the chosen architecture should preserve a clean exit hatch if pricing changes in the future.

---

## 2. Exact Conventions Inventory Across All 7 Repositories

Inspected directly from `main` worktrees under `~/Projects/misc/{elo,serialmint,garimpo,scaffold,lune,pg-state-machine,wt}` on 2026-12-12.

### 2.1 Repository Matrix

| Repo | Visibility | Toolchain | Flake Style / Formatter | Workflow Files (Lines) | Pure Nix `checks.x86_64-linux.*` | Key `packages.x86_64-linux.*` | Impure / Non-Nix CI Steps |
|---|---|---|---|---:|---|---|---|
| `scaffold` | **Private** | `nightly-2026-11-04` | Raw `genAttrs` / `nixfmt` | `ci.yml` (286), `security.yml` (251), `fuzz.yml` (87) — **624 lines** | `clippy`, `fmtNix`, `fmtProto`, `fmtRust`, `lineWidth`, `migrations`, `selectExpressionsAreOneValue`, `testOnlyQueries`, `testPostgres`, `vulnixWhitelist` (10) | `default` (`tested` + binary), `dev`, `image`, `scaffold` | Migrations-only-grow (`HEAD^1`), `dev deny` (online), `dev lint --against HEAD^1`, Docker image smoke test (`dev up` Postgres), GHCR push, `mutants --in-diff`, weekly `vulnix` + `proptest` + `nixpkgs` auto-PR, weekly `fuzz` (moving to `garimpo`) |
| `serialmint` | Public | `nightly-2026-11-04` | Raw `genAttrs` / `nixfmt` | `ci.yml` (315), `security.yml` (214) — **529 lines** | Identical 10 checks as `scaffold` | `default` (`tested` + binary), `cashu-mint`, `dev`, `image` | Same as `scaffold` (minus `fuzz` and `proptest`; plus 3 legacy migration pathspec excludes + 4-shard `mutants`) |
| `garimpo` | Public | `nightly-2026-11-04` | Raw `genAttrs` / `nixfmt` | `ci.yml` (309), `security.yml` (251), `fuzz.yml` (87) — **647 lines** | Same 10 checks + `webCheck` (SvelteKit npm check/prettier) (11) | `default` (`tested` + binary), `garimpo`, `dev`, `image`, `web`, `webImage` | Same as `scaffold` + builds/pushes second OCI image (`garimpo-web`) |
| `pg-state-machine` | **Private** | `nightly-2026-11-04` | Raw `genAttrs` / `nixfmt` | `ci.yml` (180) — **180 lines** | `clippy`, `fmtNix`, `fmtRust`, `lineWidth`, `test` (nextest + PG 18 + doctests) (5) | `dev` | `dev deny` (online), `mutants --in-diff`. (No Docker, no GHCR, no `security.yml` yet) |
| `elo` | Public | `1.99.1` | `flake-parts` / `alejandra` | `ci.yaml` (243) — **243 lines** | `elo`, `elo-clippy`, `elo-comments` (`ast-grep`), `elo-fmt`, `elo-fuzz` (build + corpus replay), `elo-test` (`bitcoind`) (6) | Mirrors all 6 checks + `default`, `elo-image`, `elo-fuzz-image` | `--rebuild .#elo .#elo.cargoArtifacts`, 6-shard `cargo mutants --in-diff`, Tailscale + Attic WAN push, Docker smoke tests (`bitcoind -regtest` + fuzz image), GHCR push (`elo`, `elo-fuzz`) |
| `wt` | Public | `1.98.0` | `flake-parts` / `alejandra` | `ci.yaml` (35) — **35 lines** | `wt`, `wt-clippy`, `wt-fmt`, `wt-test` (`git`) (4) | Mirrors all 4 checks + `default` | **None** — 100% pure Nix flake builds |
| `lune` | Public | `1.99.1` | Raw `genAttrs` / `nixfmt` | `ci.yml` (895), `pr-title.yml` (24) — **919 lines** | `cached`, `ci-cache`, `clippy`, `clippy-cross`, `clippy-cross-release`, `clippy-release`, `comments`, `deadnix`, `deny` (offline), `fmt`, `ios-inputs`, `lints`, `lints-cross`, `lints-linux`, `luned` (nextest + doctests), `nextest-cleanup`, `profiles`, `statix`, `swift`, `tla`, `typescript` (21) | `default`, `dev`, `luned` | Path-based diff planner (`code`), Attic `nix store verify` skip check (`tested`), 3-arch matrix (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`), `xcode-27` iOS simulator build, online `dev.commands.deny -- advisories`, git-history `dev.commands.lint -- --breaking`, `pr-title.yml` |

### 2.2 Structural Families & Key Findings

1. **Four families, one shared core:**
   - **Family A (`scaffold`, `serialmint`, `garimpo`):** Direct descendants of `scaffold`. They share identical `flake.nix` structure (~860–964 lines), 7 shared `nix/*.nix` helpers (`line-width.nix`, `postgres.nix`, `test-postgres.nix`, `test-only-queries.nix`, `test-postgres-check.nix`, `lgtm.nix`, `nix/dev/commands/*`), identical `security.yml` (214–251 lines), identical `fuzz.yml` (87 lines), and nearly identical `ci.yml` (286–315 lines). **All three share the exact same `'**/*.rs'` cache-key bug.**
   - **Family B (`pg-state-machine`):** Explicitly derived from `scaffold` for library crates (`flake.nix` line 4 comment), sharing `line-width.nix`, `nix/dev`, `mutants` timeout assertions, and the `'**/*.rs'` cache-key bug.
   - **Family C (`elo`, `wt`):** `flake-parts` + `crane` with `<name>-{clippy,test,fmt,...}` check attributes mirrored under `packages`. `elo` currently fragments 8 checks into 8 separate VMs + 6 uncached `mutants` VMs = **14 VMs/PR**.
   - **Family D (`lune`):** High-velocity multi-arch desktop/mobile app (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, `xcode-27` iOS). Already uses sophisticated per-group Nix caches + Attic verification + path-based change planning.

2. **Critical Flake Convention Gap Discovered:**
   - In `scaffold`, `serialmint`, and `garimpo`, **`checks.<system>.*` does NOT include the Rust test suite or binary build!** Tests run inside an unexposed intermediate derivation (`tested`) that only builds when evaluating `packages.<system>.default`, and OCI image hygiene checks only run when building `packages.<system>.image` (and `packages.<system>.webImage` in `garimpo`).
   - By contrast, `pg-state-machine` exposes `checks.<system>.test`, `elo`/`wt` expose `<name>` and `<name>-test` under `checks`, and `lune` exposes `checks.<system>.luned`.
   - Any Nix-native CI (whether `nix-fast-build`, `buildbot-nix`, or a custom daemon) that blindly evaluates only `checks.<system>.*` would **silently skip the entire test suite and OCI image check** on `scaffold`, `serialmint`, and `garimpo` unless either:
     - `checks.<system>.test` / `checks.<system>.image` are standardized across all repos, **and/or**
     - CI accepts explicit `extra_outputs` during incremental migration.

3. **Pure Nix vs. Impure Split Is Architecturally Decisive:**
   - Every repository except `wt` relies on CI steps that **cannot execute inside a pure Nix sandbox**:
     - Network-dependent advisory scans (`dev deny`, `dev vulnix`) — intentionally outside derivations so cached store paths never hide newly published CVEs.
     - Git-history comparisons (`HEAD^1` merge-parent diff for `migrations-only-grow`, `buf breaking --against`, `one_migration`).
     - Docker daemon runtime smoke tests (`docker load` + `docker run --read-only` against Postgres or `bitcoind -regtest`).
     - GitHub write operations (`GITHUB_TOKEN` `packages: write` for GHCR pushes; `contents: write` + `pull-requests: write` for weekly `nixpkgs-update` PRs).
     - Non-Linux hardware (`lune`'s `macos-latest` and `xcode-27`).

---

## 3. Candidate Architecture Comparison

### 3.1 Side-by-Side Matrix

| Dimension | Option 1: Reusable GHA Workflows + Shared Nix CI Flake (`lorenzolfm/nix-ci`) | Option 2: `buildbot-nix` on `homelab-2` | Option 3: Custom Nix-Native Daemon in `garimpo` (`nix-fast-build` + Checks API) |
|---|---|---|---|
| **Fits `homelab-2` k8s + Argo CD + PSS `restricted`?** | **High** — Reuses Issue #5 ephemeral/JIT k8s GHA runners with warm `/nix/store` + LAN Attic; zero new stateful services. | **Poor** — Maintained as a NixOS module (`services.buildbot-nix.*`); `homelab-2` is Ubuntu/Debian kubeadm k8s. Requires custom containerization or breaking GitOps with host systemd, plus Buildbot DB + worker fleet. | **Medium** — `garimpo` already runs on `homelab-2` (Rust + Postgres + k8s `batch/v1` Jobs), **but** conflicts with `garimpo`'s zero-egress (`garimpo-job-deny`) isolation model (PR CI needs GitHub, `cache.nixos.org`, Attic, RustSec, Docker). |
| **Fork-PR Safety** | **Strong + Complete UX** — Same-repo non-fork events route to `homelab-2` (dropped the `lorenzolfm`-only actor gate in `#204`; `#203` tracks a multi-contributor allowlist); fork PRs fall back automatically to free GitHub-hosted `ubuntu-latest`. Defense-in-depth at repo setting + workflow + Issue #5 JIT dispatcher. | **Weak / Split-Brain** — Evaluates incoming PRs via `nix-eval-jobs` on self-hosted workers. Blocking forks leaves external PRs with **zero CI** unless you maintain a duplicate GHA workflow for forks. | **Strong on homelab, Split-Brain on forks** — Rust webhook handler easily rejects forks before creating k8s Jobs, **but** external fork PRs still require a duplicate GHA workflow to get CI feedback. |
| **Impure / Docker / GHCR / Multi-Arch Coverage** | **100%** — One system runs `nix-fast-build` checks, `dev deny`, `dev lint --against HEAD^1`, Docker smoke tests, GHCR publish, weekly `security.yml` + `nixpkgs` auto-PRs, and `lune` macOS/iOS. | **~60% (Split-Brain)** — Only runs pure flake `checks.*` / `packages.*`. Every repo still needs GHA workflows for `dev deny`, `dev lint`, Docker smoke, GHCR push, `security.yml`, and `lune` macOS/iOS. | **~60% (Split-Brain)** — Same limitation unless you rebuild GitHub Actions features (Docker-in-Docker, GHCR auth, PR creation, macOS runners) inside `garimpo`. |
| **Per-Repo YAML Boilerplate** | **~20–30 lines** per repo (down from 180–647 lines, **~88–92% reduction**); zero duplication of caching, routing, or Attic logic. | **0 lines** for pure Nix checks, **but** still 80–250+ lines per repo for impure steps + fork fallback. | **0 lines** for pure Nix checks, **but** still 80–250+ lines per repo for impure steps + fork fallback. |
| **Shared Nix Deduplication** | **Yes** — Public `lorenzolfm/nix-ci` flake exports `nix-ci-run` + reusable `lib.*` check builders (`fmtNix`, `vulnixWhitelist`, `checkedImage`, etc.). | No (requires a separate shared flake anyway). | No (requires a separate shared flake anyway). |
| **PR Check & Failure Log UX** | **Excellent** — Native GitHub Actions UI, per-check foldable `::group::` logs from `nix-fast-build`, Markdown summary table in `$GITHUB_STEP_SUMMARY`, inline `::error::` annotations, native Re-run button. Zero public web UI to expose. | **Mixed** — Granular per-check GitHub Check Runs, **but** full logs live on Buildbot's web UI (must either expose Buildbot publicly via Cloudflare/VPS + OAuth, or lock logs behind Tailscale so public contributors can't read them). | **Good (with work)** — Native Check Runs with inline log snippets in `output.text` (capped at 65 KB), but requires implementing Check Run lifecycle, `rerequested` webhooks, cancellation on force-push, and public webhook ingress into `garimpo`. |
| **GHA `$0.002/min` Fee Exposure** | **Low & Reversible** — Fee is postponed indefinitely ($0/min today). Even if revived on private repos (`scaffold`, `pg-state-machine`), ~600 min/mo = ~$1.20/mo. Standardized `checks.*` preserves zero-flake-change exit hatch. | **Zero** for pure Nix builds. | **Zero** for pure Nix builds. |
| **Engineering & Maintenance Cost** | **Low (days)** — Zero custom daemons; Renovate keeps caller SHAs fresh automatically. | **High (weeks + ongoing)** — Operating Buildbot master/workers on non-NixOS k8s + GitHub App + public UI auth + split GHA workflows. | **Very High (weeks–months + permanent)** — Building and maintaining a bespoke CI engine inside `garimpo` while delaying fast PR CI. |

### 3.2 Detailed Evaluation of Rejected Candidates

#### Why Not Option 2 (`buildbot-nix`)?
`buildbot-nix` shines for NixOS-based multi-maintainer organizations whose CI is 100% pure Nix derivations and who are comfortable evaluating contributor PRs on dedicated NixOS builders. Here, four structural mismatches make it the wrong fit:
1. **`homelab-2` is kubeadm Kubernetes on Ubuntu/Debian, not NixOS.** Packaging and maintaining Buildbot master + worker + Nix daemon outside NixOS modules (or fighting Pod Security Standards `restricted`) adds permanent operational tax.
2. **Fork-PR hard constraint.** Running `nix-eval-jobs` on untrusted fork PRs on the homelab k8s control-plane node violates the zero-untrusted-execution constraint; blocking forks forces keeping GHA workflows for forks anyway.
3. **Split-brain CI.** Six of seven repos need online `cargo-deny`, git-history `dev lint`, Docker smoke tests, GHCR publish, and `nixpkgs` auto-PRs — none of which `buildbot-nix` replaces.
4. **Public log exposure vs. contributor visibility.** Exposing Buildbot's web UI on the internet widens `homelab-2`'s attack surface; keeping it Tailscale-only hides failure logs on public repos (`elo`, `serialmint`, `garimpo`, `lune`, `wt`).

#### Why Not Option 3 (Custom `nix-fast-build` Daemon in `garimpo`)?
`garimpo` is well-engineered for its actual job: **booked-slot, zero-egress (`garimpo-job-deny`) nightly fuzzing and full mutation sweeps** (Issue #3). Turning `garimpo` into a full PR CI engine creates three concrete problems:
1. **Breaks `garimpo`'s security boundary.** `garimpo` intentionally blocks all network ingress/egress (including DNS) for runner `Job` pods and keeps its control plane strictly Tailscale-only (`https://garimpo.tail174781.ts.net`, no Funnel). PR CI requires public GitHub webhooks, outbound GitHub/cache/RustSec/Attic network access, and Docker/GHCR privileges — the exact opposite trust profile.
2. **Still doesn't eliminate GitHub Actions.** External fork PRs, Docker smoke tests, GHCR publish, `nixpkgs` auto-PRs, and `lune`'s macOS/iOS builds still stay on GHA, leaving two CI systems to maintain.
3. **High opportunity cost.** Re-implementing GitHub App token rotation, webhook dedup/retry, merge-ref checkout, force-push Job cancellation, Check Run chunking, and re-run triggers delays fast PR CI by weeks and saddles a solo maintainer with a custom CI control plane.

---

## 4. Decision

Adopt **Option 1: Reusable GitHub Workflows + Shared Nix CI Flake**, hosted in a **new public sibling repository `lorenzolfm/nix-ci`**, paired with:

- **`homelab-2` self-hosted GHA runners (Issue #5)** with a persistent warm `/nix/store` and LAN-local Attic access for same-repo non-fork runs.
- **`nix-fast-build` (via `nix-ci-run`) inside a single consolidated CI job** per architecture, replacing 4–14 fragmented VMs per PR with one warm-store container evaluating and building all flake checks and packages in parallel.
- **`garimpo` (Issue #3) kept strictly focused** on zero-egress nightly batch fuzzing and full mutation-testing sweeps.
- **Private `lorenzolfm/ci` (renamed `lorenzolfm/garimpo` by ADR-003) kept private** for homelab audits, hardware inventories, security policies, and ADRs; **`lorenzolfm/nix-ci` kept public** with **zero private/homelab details** so both public (`elo`, `serialmint`, `garimpo`, `lune`, `wt`) and private (`scaffold`, `pg-state-machine`) repositories can call its workflows and import its flake.

### Scope Boundary for `lune`
`lune` has unique requirements (path-based change planner, Attic `nix store verify` pre-check, 3-arch Linux/macOS matrix, `xcode-27` iOS simulator, Swift/TLA+/TypeScript checks). Rather than complicating `rust-nix-ci.yml` with `lune`-only branches, `lune` will:
1. Consume `nix-ci-run` and shared Nix helpers from `lorenzolfm/nix-ci` for its `x86_64-linux` / `aarch64-linux` / `aarch64-darwin` Nix jobs.
2. Adopt the standardized fork-safe self-hosted runner routing on `x86_64-linux` (`homelab-2`).
3. Keep its specialized path-filter (`code`), multi-arch matrix orchestration, `ios` (`xcode-27`), and `pr-title.yml` in `lune/.github/workflows/` (with multi-arch caching/MacBook builder tracked in Issue #7).

---

## 5. Standardized Flake & Security Contract

### 5.1 Flake Output Contract

All Rust + Nix repositories converge on a single, minimal flake interface (making CI uniform today and trivially portable to any Nix-native runner in the future):

| Flake Output | Required? | Semantics |
|---|---|---|
| `checks.<system>.*` | **Required** | Every pure, sandboxable PR gate (`clippy`, `test`, `fmtRust`, `fmtNix`, `lineWidth`, `migrations`, etc.). Evaluated and built in parallel in one `nix-fast-build` pass. |
| `packages.<system>.default` | Optional (binaries/services) | Primary release package. Built via `--extra-output` (or referenced from `checks.<system>.package`) so release compilation is always verified. |
| `packages.<system>.image` (+ extra images) | Optional (services) | Rootless OCI image tarball validated at Nix build time (non-root user, minimal binaries). Built via `--extra-output` and smoke-tested/pushed on `main`. |
| `packages.<system>.dev` | Optional (`scaffold` family & `lune`) | Project CLI (`writeShellApplication`, shellchecked at build time) providing impure commands: `dev deny` (online RustSec), `dev lint --against <ref>` (git-history checks), `dev vulnix` (NVD scan). |

**Non-breaking migration for `scaffold`, `serialmint`, and `garimpo`:**
- Immediately supported via `extra_outputs: packages.x86_64-linux.default packages.x86_64-linux.image` (plus `packages.x86_64-linux.webImage` in `garimpo`).
- Follow-up cleanup can expose `checks.<system>.test = tested;` (or `checks.<system>.package = default;`) so `nix flake check` / `nix-fast-build` covers tests with zero `extra_outputs`.

### 5.2 Zero-Private-Details Public Repo Contract (`lorenzolfm/nix-ci`)

Because `lorenzolfm/nix-ci` is **public**, it must **never** contain:
- Tailscale tailnet domains (`*.tail174781.ts.net`), OAuth client IDs, or homelab IPs (`10.0.1.x`).
- Hardcoded Attic endpoints or public keys (configured directly in `/etc/nix/nix.conf` on `homelab-2` runners, or passed via GitHub repository/org Variables `vars.ATTIC_CACHE`).
- Hardcoded internal runner labels (passed via `vars.SELF_HOSTED_RUNNER`, defaulting to `""` → `ubuntu-latest` so forks or external users calling the workflow always fall back cleanly).

All reusable workflow references and third-party actions are **pinned by full 40-char commit SHA** (matching the existing convention in `pg-state-machine`, `scaffold`, `serialmint`, `garimpo`, and `lune`) and kept fresh via Renovate.

### 5.3 Three-Layer Fork-PR & Anti-DoS Defense in Depth

| Layer | Enforcement | Threat Mitigated |
|---|---|---|
| **1. GitHub Repo Settings** (Issue #4) | Enable *"Require approval for all outside collaborators"* on every public repo (`elo`, `serialmint`, `garimpo`, `lune`, `wt`). | Blocks automatic workflow execution on external PRs before any job queues. |
| **2. Workflow Routing** (`garimpo` / `lorenzolfm/nix-ci`) | In `garimpo` (updated in `#204`), `runs-on` routes to `fromJSON(vars.SELF_HOSTED_RUNNER)` **only on an explicit same-repo event allowlist**: `vars.SELF_HOSTED_RUNNER != '' && (github.event_name == 'push' \|\| github.event_name == 'workflow_dispatch' \|\| (github.event_name == 'pull_request' && github.event.pull_request.head.repo.full_name == github.repository))`; otherwise routes to `ubuntu-latest`. `scheduled-checks.yml` allowlists `schedule` or `workflow_dispatch`; Attic push stays gated to `push` on `refs/heads/main`. *(The reusable `prototypes/shared-ci` templates still enforce a single `trusted_actor` input, defaulting to `lorenzolfm`, for public multi-repo use; `#203` tracks a declared multi-contributor allowlist.)* | Ensures approved fork PRs, `pull_request_target`, and disallowed events automatically run on free, ephemeral GitHub-hosted VMs with zero homelab access. |
| **3. Dispatcher & Runtime Isolation** (Issues #4, #5 & `homelab#704`) | Issue #5's `workflow_job` JIT webhook spawner independently verifies non-fork same-repo origin and an explicit event allowlist before calling `generate-jitconfig` (`lorenzolfm/homelab#704` dropped the `ALLOWED_ACTOR` gate in lockstep with `#204`); runner pods run non-root with Calico `NetworkPolicy` (GitHub + LAN Attic only, zero cluster/host secrets). | Prevents a malicious fork PR that edits `.github/workflows/ci.yml` from hijacking a self-hosted runner even if a maintainer clicks "Approve and run". |

---

## 6. Prototype & Empirical Benchmark Validation

A working prototype of Option 1 lives under [`prototypes/shared-ci/`](../prototypes/shared-ci/README.md):
- [`prototypes/shared-ci/flake.nix`](../prototypes/shared-ci/flake.nix) — provides `packages.<system>.nix-ci-run` (wrapping `nix-fast-build 2.1.0` with JSON report merging, Markdown summary generation for `$GITHUB_STEP_SUMMARY`, and `::error::` annotations), `packages.<system>.nix-ci-publish` (daemonless OCI publishing via `skopeo`, compatible with rootless PSS `restricted` Kubernetes pods), plus reusable Nix check builders (`mkFmtNix`, `mkVulnixWhitelistCheck`, `mkCheckedImage`). Verified with `nix flake check` (`shellcheck`, CLI boundary tests, `mkCheckedImage`/`mkVulnixWhitelistCheck` tests, `actionlint`, and `nixfmt --check`).
- [`prototypes/shared-ci/workflows/rust-nix-ci.yml`](../prototypes/shared-ci/workflows/rust-nix-ci.yml) (read-only `contents: read`), [`rust-nix-publish.yml`](../prototypes/shared-ci/workflows/rust-nix-publish.yml) (`packages: write` on `main` pushes only, so non-publishing repos like `pg-state-machine` and `wt` never grant `packages: write`), & [`rust-nix-security.yml`](../prototypes/shared-ci/workflows/rust-nix-security.yml) — reusable workflows validated with `actionlint` (0 errors, 0 warnings).
- [`prototypes/shared-ci/examples/`](../prototypes/shared-ci/examples/) — concrete caller workflows for `serialmint` (public), `pg-state-machine` (private), and `elo` (public `flake-parts`).

### 6.1 Empirical Benchmarks (1 Public Repo, 1 Private Repo)

Executed locally on 2026-12-12 using `GITHUB_ACTIONS=true nix run path:./prototypes/shared-ci#nix-ci-run` against clean git checkouts (`git+file://...`) on the local Linux workstation (AMD Ryzen 9 9950X, `--eval-workers 4`) to validate parallel evaluation, shared `cargoArtifacts` consolidation, failure UX, and `nix-ci-run` overhead.

> **Hardware calibration note:** These numbers validate the **architectural consolidation and warm-store DX** on fast local hardware. `homelab-2` (Intel i7) will be ~2–3× slower on cold Rust compilation than the 9950X, while still delivering ~1–3 minute incremental warm-store PRs versus 15–25+ minutes on 2–4 vCPU ephemeral GitHub-hosted runners. Exact `homelab-2` wall-time calibration is tracked in Issue #5.

#### Benchmark 1: `lorenzolfm/serialmint` (Public — Family A Service)
- **Targets evaluated & built in 1 job:** 12 total (`10 checks.x86_64-linux.*` + `packages.x86_64-linux.default` + `packages.x86_64-linux.image`).
- **Scenario:** Warm `deps`/`tested`/lint checks in `/nix/store`, with `git+file://` injecting `CASHU_MINT_COMMIT = self.rev` so the top-level workspace crates (`features`, `handlers`, `cashu-mint`) recompiled and linked, and the rootless OCI image rebuilt and verified — directly modeling an incremental PR edit.

| Metric | Current GHA Baseline (from Audit) | Prototype `nix-ci-run` (Single Warm-Store Job) |
|---|---|---|
| VMs / Jobs spawned per PR (excl. `mutants`) | 3 separate VMs (`clippy`, `checks`, `package`) + 4 `mutants` VMs | **1 consolidated Nix job** |
| All 10 `checks.x86_64-linux.*` | ~5m (`clippy`) + ~2m (`checks`) | **0.06s – 0.31s each** (warm) |
| `packages.x86_64-linux.default` (incremental relink) | ~15m (`package`) | **45.69s** |
| `packages.x86_64-linux.image` (build + non-root/binary audit) | included in 15m `package` | **5.70s** |
| **Total wall time** | **~15–24m** (up to 90.8m with `mutants`) | **72.66s** |
| Workflow YAML in repo (`ci.yml`) | 315 lines | **~45 lines (-86%)** |

#### Benchmark 2: `lorenzolfm/pg-state-machine` (Private — Family B Library)
- **Targets evaluated & built in 1 job:** 5 total (`clippy`, `fmtNix`, `fmtRust`, `lineWidth`, `test` running 59 nextest tests on ephemeral PostgreSQL 18 clusters + doctests).
- **Scenario:** First run completely **cold** (0/5 checks in `/nix/store`, including nightly Rust + Cargo deps + Postgres 18 + all 59 tests); second run **warm**.

| Metric | Current GHA Baseline (from Audit) | Prototype Cold Build | Prototype Warm Run |
|---|---|---|---|
| VMs / Jobs spawned per PR (excl. `mutants`) | 4 separate VMs (`clippy`, `fmt`, `lint`, `test`) — **currently blocked (4s billing failure)** | **1 consolidated Nix job** | **1 consolidated Nix job** |
| `checks.x86_64-linux.fmtNix` | separate VM + Nix install | 1.85s | 0.11s |
| `checks.x86_64-linux.lineWidth` | separate VM + Nix install | 1.75s | 0.09s |
| `checks.x86_64-linux.fmtRust` | separate VM + Nix install | 127.05s *(parallel)* | 0.11s |
| `checks.x86_64-linux.clippy` | separate VM + Nix install | 130.49s *(parallel)* | 0.16s |
| `checks.x86_64-linux.test` (59 PG 18 tests + doctest) | separate VM + Nix install | 136.66s *(parallel)* | 0.17s |
| **Total wall time** | **Blocked (billing)** / ~10–15m when unblocked | **145.74s** (all 5 shared 1 `deps` build) | **7.96s** |
| Workflow YAML in repo (`ci.yml`) | 180 lines | **~24 lines (-87%)** | **~24 lines (-87%)** |

### 6.2 DX, Failure Logs, and Real Issues Caught by Prototyping

Running the prototype for real surfaced **five concrete DX & correctness findings** that were fixed immediately in `prototypes/shared-ci/`:

1. **Failure log isolation & PR UX validated:** When `serialmint`'s `lineWidth` check intentionally failed during an initial `path:` run (because gitignored `.postgres/` files entered the store), `nix-fast-build` kept going across all 12 targets, prefixed exact failing lines (`lineWidth> ./.postgres/log:1: 132 characters, more than 100`), printed the `nix log` command, and `nix-ci-run` generated a clean Markdown table highlighting `checks.x86_64-linux.lineWidth | **FAIL** | 5.39 | build exited with 1` alongside the 11 passing targets.
2. **Nested `::group::` bug caught under `GITHUB_ACTIONS=true`:** `nix-fast-build 2.1.0` automatically emits per-derivation `::group::✔ <attr> (0s)` / `::endgroup::` blocks when `GITHUB_ACTIONS=true`. Wrapping `nix-fast-build` in an outer `::group::` caused invalid nested groups in GHA; removed the outer wrapper so each check gets its own native foldable log section.
3. **Single-derivation JSON report quirk:** When `--flake .#packages.x86_64-linux.default` targets a single derivation rather than an attrset, `nix-fast-build` emits `"attr": ""` in its JSON report. `nix-ci-run` normalizes empty `attr` back to its scope name (`packages.x86_64-linux.default`).
4. **Deprecated `--no-link` flag:** `nix-fast-build 2.1.0` defaults to no out-links and warns on `--no-link`; omitted from `nix-ci-run`.
5. **GitHub Actions static checks (`actionlint`):** Caught `secrets.ATTIC_TOKEN` inside a step `if:` expression (disallowed by GHA — moved check into bash `[[ -n "$ATTIC_TOKEN" ]]`) and non-standard `concurrency.queue: max` (replaced with `cancel-in-progress: false`).

---

## 7. Phased Migration Plan for All 7 Repositories

### Prerequisites
- **Issue #1** (unblock private repo GHA billing) and **Issue #4** (enable *"Require approval for all outside collaborators"* on all public repos).
- **Issue #5** (`homelab-2` self-hosted runners with warm `/nix/store`, LAN Attic, and dispatcher-level non-fork enforcement) — can roll out in parallel because `rust-nix-ci.yml` defaults gracefully to `ubuntu-latest` whenever `vars.SELF_HOSTED_RUNNER` is unset!
- **Issue #3** (move scheduled `fuzz.yml` and heavy `mutants` sweeps to `garimpo`) — removes the remaining 60–273 min batch jobs from PR/cron GHA workflows.

### Phase 1: Bootstrap Public `lorenzolfm/nix-ci` Repository
1. Create public repository `lorenzolfm/nix-ci` seeded from `prototypes/shared-ci/` (moving `workflows/*.yml` to `.github/workflows/*.yml`).
2. Audit `lorenzolfm/nix-ci` to verify zero homelab hostnames, Tailscale IDs, or secrets exist anywhere in git history.
3. Add CI to `lorenzolfm/nix-ci` itself running `nix flake check` (`shellcheck`, `nixfmt`), `actionlint`, and a self-hosted smoke test.
4. Configure Renovate in target repos (or `homelab`/repo configs) to update pinned `lorenzolfm/nix-ci` SHAs automatically.

### Phase 2: Pilot on 2 Repos (1 Private + 1 Public)
1. **`lorenzolfm/pg-state-machine` (Private pilot):**
   - Replace 180-line `ci.yml` with ~22-line caller (`examples/pg-state-machine-ci.yml`).
   - Verify cold/warm PR latency on `homelab-2` (`vars.SELF_HOSTED_RUNNER`), confirm `$GITHUB_STEP_SUMMARY` table and `dev deny` pass, and confirm zero GHA hosted-minute burn.
2. **`lorenzolfm/wt` (Public pure-Nix pilot) or `lorenzolfm/serialmint` (Public service pilot):**
   - Extract `serialmint`'s Docker image smoke test into `scripts/ci/smoke-image.sh`.
   - Replace 315-line `ci.yml` + 214-line `security.yml` (529 lines total) with ~30-line `ci.yml` + ~18-line `security.yml` callers.
   - Test a simulated external/fork PR (or secondary GitHub test account) to verify **automatic fallback to `ubuntu-latest`** with zero `homelab-2` execution.

### Phase 3: Migrate Remaining `scaffold` Family (`scaffold`, `garimpo`)
1. Extract image smoke-test script (`scripts/ci/smoke-image.sh`) in `scaffold` and `garimpo` (same pattern as `serialmint`).
2. Replace `ci.yml` + `security.yml` in both repos with ~45-line `ci.yml` (calling `rust-nix-ci.yml` + `rust-nix-publish.yml`) + ~18-line `security.yml` callers pointing at pinned `lorenzolfm/nix-ci` SHA (`garimpo` passes `extra_outputs: packages.x86_64-linux.default packages.x86_64-linux.image packages.x86_64-linux.webImage` and 2 GHCR targets in `images_json`).
   - *Note on Docker smoke tests vs. PSS `restricted`:* GHCR publishing uses `skopeo` (`nix-ci-publish`) and requires **no Docker daemon**, so it runs directly on rootless `homelab-2` pods with a warm `/nix/store`. If a repo's `image_smoke_script` invokes `docker run`, either run the smoke test with rootless runtime support or omit `image_smoke_*` on PSS `restricted` pods and run the smoke test in a lightweight `ubuntu-latest` job (tracked alongside runner image design in Issue #5).
3. Retire `fuzz.yml` in `scaffold` and `garimpo` once Issue #3 (`garimpo` nightly scheduler) is live.
4. *(Optional Nix deduplication)* Gradually import `nix-ci.lib.${system}.{mkFmtNix, mkVulnixWhitelistCheck, mkCheckedImage, ...}` into `scaffold`, `serialmint`, `garimpo`, and `pg-state-machine` to shrink their 450–964 line `flake.nix` files and expose `checks.<system>.test` directly.

### Phase 4: Migrate `flake-parts` Family (`elo`, `wt`)
1. **`wt`:** Replace 35-line 4-VM matrix `ci.yaml` with a ~18-line caller running all 4 checks in 1 warm-store job.
2. **`elo`:**
   - Extract `bitcoind -regtest` + fuzz image Docker smoke tests into `scripts/ci/smoke-elo.sh`.
   - Replace 243-line, 14-VM `ci.yaml` with ~45-line caller (`examples/elo-ci.yml`) using `rebuild_outputs: elo elo.cargoArtifacts` and `rust-nix-publish.yml` (`images_json`) for `elo` + `elo-fuzz` (after Issue #3 offloads 6-shard `mutants` to `garimpo`).
   - Retire Tailscale-from-GHA WAN Attic pushing on `elo` (eliminating stale `github-runnervm*` Tailscale nodes and 141s WAN uploads).

### Phase 5: Partial Adoption on `lune`
1. Keep `lune`'s path-based diff planner (`code`), multi-arch matrix, `xcode-27` iOS simulator, and `pr-title.yml` in `lune/.github/workflows/`.
2. Switch `lune`'s `x86_64-linux` lint/daemon/release jobs to invoke `nix-ci-run` on `homelab-2` for same-repo non-fork runs (falling back to `ubuntu-latest` for forks), eliminating WAN Attic pushes from Linux GHA runners.

### Expected Impact Summary

| Repository | Current Workflow Lines | Post-Migration Caller Lines | VMs/PR Before → After (excl. nightly `garimpo`) |
|---|---:|---:|---|
| `scaffold` (Private) | 624 | ~48 (`ci` + `security`) | 4 + 13 weekly fuzz → **1** |
| `serialmint` (Public) | 529 | ~48 (`ci` + `security`) | 7 → **1** |
| `garimpo` (Public) | 647 | ~52 (`ci` + `security`) | 4 + weekly fuzz → **1** |
| `pg-state-machine` (Private) | 180 | ~22 (`ci`) | 5 → **1** |
| `elo` (Public) | 243 | ~30 (`ci`) | 14 → **1** |
| `wt` (Public) | 35 | ~18 (`ci`) | 4 → **1** |
| `lune` (Public, partial) | 919 | ~750 *(uses `nix-ci-run` + `homelab-2` on x86_64)* | 5–6 → **1** (`x86_64-linux`) + arm/mac/iOS |
| **Total (6 full-migration repos)** | **2,258 lines** | **~218 lines (-90%)** | **38+ VMs/PR → 6 consolidated jobs** |

---

## 8. Consequences, Risks & Exit Hatch

### Positive Consequences
- **Single source of truth:** Fixing caching, runner routing, Attic auth, or pinned action SHAs happens once in `lorenzolfm/nix-ci` and propagates via Renovate SHA bumps.
- **Zero split-brain CI:** Pure Nix checks, online `cargo-deny`, git-history lints, Docker smoke tests, GHCR pushes, and weekly `nixpkgs` auto-PRs all remain visible in one native GitHub PR UI.
- **Zero homelab exposure to forks** while preserving full automated CI feedback for external contributors via free `ubuntu-latest`.
- **Clean separation of concerns:** `homelab-2` runners + `nix-ci` own interactive PR CI; `garimpo` keeps its strict zero-egress security boundary for nightly fuzzing and mutation sweeps.

### Risks & Mitigations
- **Risk: Caller workflow SHA drift across 7 repos.**
  - *Mitigation:* Configure Renovate regex/github-actions manager to open weekly SHA-bump PRs (or group them) whenever `lorenzolfm/nix-ci` tags a release.
- **Risk: Single consolidated job hides which individual check failed.**
  - *Mitigation:* Validated in prototype — `nix-fast-build` creates native per-check foldable `::group::` sections, and `nix-ci-run` prints a per-target Markdown table to `$GITHUB_STEP_SUMMARY` plus individual `::error::` annotations.
- **Risk: GitHub later revives a self-hosted runner fee on private repos.**
  - *Mitigation (Exit Hatch):* Because all 7 repos standardize on `checks.<system>.*` + `nix-fast-build`, pure Nix checks on private repos (`scaffold`, `pg-state-machine`) can be shifted to a lightweight Checks API webhook runner on `homelab-2` without changing a single `flake.nix`.
- **Risk: `homelab-2` Intel i7 proves slower than expected under concurrent PR bursts.**
  - *Mitigation:* Issue #5 benchmarks actual `homelab-2` PR latency; if insufficient, the exact same `lorenzolfm/nix-ci` workflows work unchanged by pointing `vars.SELF_HOSTED_RUNNER` at a Hetzner auction box or off-hours overflow runner.
