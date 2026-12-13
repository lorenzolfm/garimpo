# AGENTS.md

Instructions for automated coding agents and contributors working on `lorenzolfm/ci` (`garimpo`).

## Automated CI Checks (Local Equivalents)

Every pull request and push to `main` runs `.github/workflows/ci.yml`. Weekly security and
hardening drift checks run in `.github/workflows/scheduled-checks.yml`. Run the matching local
commands before opening or updating a pull request.

### 1. Flake Checks (All 12 Checks)

Run all 12 checks defined in `flake.nix` (`clippy`, `fmtRust`, `fmtNix`, `fmtProto`, `migrations`,
`webCheck`, `lineWidth`, `selectExpressionsAreOneValue`, `testOnlyQueries`, `vulnixWhitelist`,
`test`, `testPostgres`):

```sh
nix flake check --no-update-lock-file
```

To run the exact consolidated `nix-fast-build` invocation used in `.github/workflows/ci.yml`
(all checks plus default package and all 3 Linux OCI images):

```sh
nix run --no-update-lock-file path:./prototypes/shared-ci#nix-ci-run -- \
  --flake . \
  --eval-workers 4 \
  --extra-output packages.x86_64-linux.default \
  --extra-output packages.x86_64-linux.image \
  --extra-output packages.x86_64-linux.workerImage \
  --extra-output packages.x86_64-linux.webImage
```

### 2. Default Package and OCI Image Builds

Build the default binary and all 3 Linux OCI images individually:

```sh
nix build --no-update-lock-file --no-link .#default
nix build --no-update-lock-file --no-link .#image
nix build --no-update-lock-file --no-link .#workerImage
nix build --no-update-lock-file --no-link .#webImage
```

### 3. RustSec Advisories, Banned Crates, and Sources (`dev deny`)

```sh
nix run --no-update-lock-file .#dev -- deny
```

### 4. Git-Aware Repository Lints (`dev lint`)

Runs all 11 rules in `nix/dev/commands/lint.nix` (`nix`, `proto`, `breaking`, `modules`, `layers`,
`clippy-configs`, `ast-grep`, `comments`, `doctests`, `migrations`, `one-migration`):

```sh
nix run --no-update-lock-file .#dev -- lint --against HEAD^1
```

### 5. Runtime Closure NVD Vulnerability Scan (`dev vulnix`)

Runs in `.github/workflows/scheduled-checks.yml` (`security-scan` job) against `.#default`:

```sh
nix build --no-update-lock-file --no-link .#default
nix run --no-update-lock-file .#dev -- vulnix
```

### 6. Public Repository Hardening Drift Check

Runs in `.github/workflows/scheduled-checks.yml` (`hardening-drift` job). Exits `0` when all
public repositories enforce `all_external_contributors`, `2` on drift, and `1` on API errors:

```sh
./scripts/harden-public-repos.sh --check
```

## Repository Conventions Enforced by CI

- **Line width (`<= 100` chars):** `lineWidth` in `flake.nix` enforces `max_width = 100` from
  `rustfmt.toml` across tracked files (including `.github/workflows/*.yml` and `AGENTS.md`).
- **No comments in scanned files:** The `comments` rule in `dev lint` forbids comments in scanned
  source and YAML files (including `#` comments inside `.github/workflows/*.yml` and `run:` blocks).
- **Formatting:** Run `nix fmt` (or `nix run --no-update-lock-file .#dev -- fmt`) to format Rust,
  Nix, and Proto files and check line widths.
- **Pinned GitHub Actions:** Pin every third-party GitHub Action to a full 40-character commit SHA.
- **Workflow permissions and routing:** Keep CI workflows strictly read-only (`contents: read`)
  and never hardcode homelab hostnames, IP addresses, Tailscale domains, or secrets.

## Optional Repository Variables and Secrets for CI

- `vars.SELF_HOSTED_RUNNER`: JSON array of self-hosted runner labels for trusted `lorenzolfm`
  non-fork runs (e.g. `["self-hosted","linux","x64","nix"]`). When empty, jobs use `ubuntu-latest`.
- `vars.ATTIC_CACHE`: Optional Attic binary cache name (used only on trusted self-hosted runs).
- `vars.ATTIC_ENDPOINT`: Optional Attic server URL (requires `vars.ATTIC_CACHE`).
- `secrets.ATTIC_TOKEN`: Optional Attic push token (if the runner lacks local Attic auth).
- `secrets.HARDENING_AUDIT_TOKEN`: Optional read-only GitHub token used by `hardening-drift` to
  audit Actions settings across all public `lorenzolfm` repositories.
