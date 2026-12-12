# Shared Rust + Nix CI Prototype (`prototypes/shared-ci/`)

This prototype validates **Option 1** from [ADR-001](../../docs/adr-001-shared-rust-nix-ci.md): a public sibling repository (`lorenzolfm/nix-ci`) combining a shared Nix CI flake (`nix-ci-run` + reusable check builders) with parameterized reusable GitHub Workflows.

## Contents

- `flake.nix` — Provides:
  - `packages.<system>.nix-ci-run`: `writeShellApplication` wrapper around `nix-fast-build` that evaluates & builds `checks.<system>` (plus optional `--extra-output` targets) in parallel, writes a Markdown summary table to `$GITHUB_STEP_SUMMARY`, and emits `::error::` annotations on failed derivations.
  - `lib.<system>.{mkFmtNix, mkVulnixWhitelistCheck, mkCheckedImage}`: reusable Nix check builders extracted from the `scaffold` family.
- `workflows/rust-nix-ci.yml` — Reusable GitHub Workflow (moves to `.github/workflows/` when promoted to `lorenzolfm/nix-ci`) with fork-safe runner routing and zero hardcoded homelab details.
- `workflows/rust-nix-security.yml` — Reusable weekly security scan (`dev deny` + `dev vulnix` + optional randomized `proptest` sweep + `nixpkgs` auto-PR).
- `examples/` — Concrete ~20–30 line caller workflows for `serialmint` (public), `pg-state-machine` (private), and `elo` (public `flake-parts`).

## Running Locally

Validate the prototype flake itself (`shellcheck`, `--help` smoke test, `nixfmt --check`):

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
