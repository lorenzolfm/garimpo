# garimpo

Self-hosted Rust + Nix CI, continuous fuzzing and mutation testing for `lorenzolfm`'s repositories: `garimpo` (server), `garimpo-worker` and `garimpo-web`. This repo was called `ci`; it takes over the earlier standalone `garimpo` project (#29).

## Goals

1. **Order-of-magnitude faster PR CI** (target: 1–3 min per PR instead of 10–90 min) at **$0/month** marginal infra cost.
2. **Homelab-first self-hosted execution:** Reuse existing homelab hardware (`homelab-2` + LAN Attic binary cache + Tailscale/VPS networking) without interfering with the `nixos` workstation during work hours.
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

Pull requests report the aggregate check `garimpo / all`. Pushes report `garimpo (push) / all`.
Use the PR check for pull request rules. For branch-specific automation, match the push check
and verify the ref on the linked Garimpo run. Two branches can report the same check name and
commit with different comparison bases. If two PRs share a head commit, the linked run shows
the PR ref, and its `GetRun` response includes the base SHA. History steps receive the PR target
SHA or the push's previous tip in `GARIMPO_BASE_SHA`. A new branch has no previous tip.

Garimpo evaluates non-draft PRs when they open, reopen, or receive a new head commit. Pushes to
non-default branches with an open same-repo PR start no push run because the PR event covers the
commit; opening a PR while a push run on that commit is still active cancels the push run's queued
jobs without failing the PR. Pushes to branches without an open PR and pushes to the default branch
still run. After marking a draft ready or changing its target branch, reopen the PR or push a new
commit to get a check against the current target. This also refreshes an open PR whose last check
came from a push before the naming change.

See the [GitOps Runbook](docs/gitops-runbook.md) for the full `projects.toml` reference and machine enrollment commands.

## Documents

- [2026-12-12 Merged CI Audit & Architecture Findings](docs/audit-2026-12-12.md) — empirical data across active repos, root causes (merged from both Antigravity and Claude Code analyses), option comparison, and execution roadmap.
- [ADR-003: This repo becomes `garimpo` and takes over the standalone `garimpo` project](docs/adr-003-garimpo-takeover.md) — naming, mapping of old `garimpo` concepts to this repo's issues, crate-by-crate port plan, schema merge, and what happens to each open old `garimpo` issue.
- [GitOps Runbook: Projects and Machine Enrollment](docs/gitops-runbook.md) — adding/removing repos in `projects.toml`, minting CLI pairing tokens, enrolling homelab/NixOS/darwin workers, re-pairing after state-dir loss, and revoking machines.
- [Observability](docs/observability.md) — OTel metrics, labels, histogram buckets, and local inspection with `dev lgtm`.
- [`garimpo-worker` container image and Kubernetes deployment](docs/worker.md) — self-contained OCI image layout outside `/nix/store`, homelab-2 pod manifest over `github-runner-nix-daemon`, and local verification runbook.

## Execution Order

See GitHub Issues for active tracking:

1. **Unblock private repos** — fix GitHub Actions billing/spending limit.
2. **Immediate workflow fixes** — fix `**/*.rs` cache-key busting, wire up Attic, cache `mutants` builds, stop over-fragmenting VMs.
3. **Move batch fuzzing & full mutants to `garimpo`** — immediately cut `scaffold` (~273 min/run fuzz) and `serialmint`/`garimpo`/`elo` (60–90m mutants).
4. **Scale & harden `homelab-2` self-hosted runners** — persistent warm `/nix/store`, right-sized resources, multi-repo runner strategy (free GitHub Org vs. JIT webhook spawner), and strict fork-PR security guardrails.
5. **Unify Rust + Nix CI across all repos** — evaluate reusable workflows + shared Nix CI flake vs. `buildbot-nix` vs. custom Nix-native GitHub Checks daemon.
6. **Optional desktop idle overflow & multi-arch (`lune`)** — keep workstation untouched during work hours; evaluate idle/off-hours `garimpo` capacity and MacBook remote builder for `aarch64-darwin`/`aarch64-linux`.
