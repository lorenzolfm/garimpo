# Shared Rust + Nix CI Prototype (`prototypes/shared-ci/`)

This prototype validates **Option 1** from [ADR-001](../../docs/adr-001-shared-rust-nix-ci.md): a public sibling repository (`lorenzolfm/nix-ci`) combining a shared Nix CI flake (`nix-ci-run`, `nix-ci-publish`, and reusable check builders) with parameterized reusable GitHub Workflows.

## Contents

- `flake.nix` — Provides:
  - `packages.<system>.nix-ci-run`: `writeShellApplication` wrapper around `nix-fast-build` that evaluates & builds `checks.<system>` (plus optional `--extra-output` targets) in parallel, writes a Markdown summary table to `$GITHUB_STEP_SUMMARY`, and emits `::error::` annotations on failed derivations.
  - `packages.<system>.nix-ci-publish`: `writeShellApplication` wrapper around `skopeo` that validates `images_json`, builds OCI image archives, and pushes them to GHCR with **zero Docker daemon** (works in rootless Kubernetes pods and on `ubuntu-latest`).
  - `lib.<system>.{mkFmtNix, mkVulnixWhitelistCheck, mkCheckedImage}`: reusable Nix check builders.
- `workflows/rust-nix-ci.yml` — Read-only (`contents: read`) reusable GitHub Workflow (moves to `.github/workflows/` when promoted to `lorenzolfm/nix-ci`) with allowlisted fork-safe runner routing and zero hardcoded homelab details.
- `workflows/rust-nix-publish.yml` — Dedicated GHCR publishing reusable workflow (`packages: write`, `push` to `main` only) so non-publishing repos never need to grant `packages: write`. A separate `attest` job (`id-token: write`, `attestations: write`) signs SLSA build provenance for the pushed digests, so the job that builds caller code never holds the signing token. Callers must grant all four permissions; the workflow exposes the published `{attr, image, digest, tags}` records as the `digests_json` output.
- `workflows/rust-nix-security.yml` — Reusable weekly security scan (`dev deny` + `dev vulnix` + optional randomized `proptest` sweep + `nixpkgs` auto-PR).
- `examples/` — Concrete caller workflows for `serialmint` (public), `pg-state-machine` (private), and `elo` (public `flake-parts`).

## Running Locally

All six prototype checks (`shared-ci-*`), `actionlint`, `nixfmt --check`, `statix`, and `deadnix` are wired into the repository root guardrails:

```sh
nix flake check
dev lint
dev fmt --check
```

You can also validate the prototype flake standalone (`shellcheck`, CLI boundary tests, `mkCheckedImage`, `mkVulnixWhitelistCheck`, `actionlint`, `nixfmt --check`):

```sh
nix flake check path:./prototypes/shared-ci
```

Run `nix-ci-run` against any local Rust + Nix flake (example: `serialmint` or `pg-state-machine`):

```sh
nix run path:./prototypes/shared-ci#nix-ci-run -- \
  --flake path:$HOME/Projects/misc/serialmint/main \
  --extra-output packages.x86_64-linux.default \
  --extra-output packages.x86_64-linux.image \
  --eval-workers 4
```
