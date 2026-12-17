# Product rename checklist

Use this inventory when a new name is chosen. Decide which identifiers should stay stable for
existing clients and installations. Run `git grep -in garimpo` and `git ls-files | grep -i garimpo`
in both this repository and `lorenzolfm/homelab` to catch additions since this list was written.

## GitHub and required checks

- [ ] Rename `lorenzolfm/garimpo` in homelab's `tofu/github/`. Review state moves, imports,
  Actions variables, runner routing and repository rules. Preserve the repository ID and check
  redirects for clones and issues. Keep the predecessor `garimpo-old` separate.
- [ ] Review the GitHub App `garimpo-lorenzolfm` (GitHub reserves `garimpo`), its slug, installation
  links, webhook URL and credentials in homelab. Verify delivery on an installed repository.
- [ ] Coordinate `features/src/github.rs` with rulesets and branch protection on every enrolled
  repository. Verify the new PR aggregate check from the expected App before retiring
  `garimpo / all`. Check per-job names and the separate `garimpo (push) / all` on main.
  The `github` Actions workflow in `.github/workflows/ci.yml` has its own display name.

## Builds and clients

- [ ] Update Rust crates and binaries `garimpo` and `garimpo-worker` in the root and worker
  `Cargo.toml`, repository metadata, lockfiles, CLI output, scripts and test fixtures.
  Review `garimpo-web` in `frontend/package*.json`, UI copy, icons, `site/`, README and runbooks.
- [ ] Check `flake.nix`, `nix/dev/`, `nix/modules/`, `services.garimpo-worker` and downstream
  NixOS and Darwin configurations. Preserve worker state paths and pairing during upgrades.
- [ ] Plan compatibility for `garimpo.toml` in enrolled repositories, `GARIMPO_*` variables,
  `garimpo-job-run`, job labels and `garimpo.io/*` annotations. Review examples and job scripts.
- [ ] Treat `garimpo.v1` and `garimpo.admin.v1` in `proto/` as API contracts. If changed, update
  Rust includes, regenerate frontend bindings and migrate RPC permission paths together.
- [ ] Verify package ownership and pull access for GHCR images `garimpo`, `garimpo-worker`,
  `garimpo-fuzz` and `garimpo-web`, plus Docker Hub's `garimpo-site`. Update
  `nix/dev/commands/publish.nix`, Actions deployment steps, homelab image pins and
  deployment policy tests.

## Routing and operations in homelab

- [ ] Update `tofu/cloudflare/main.tf` and `waf.tf`. Test the public site at `garimpo.lorenzo.sh`
  and webhook ingress at `garimpo-hooks.lorenzo.sh` independently.
- [ ] Review the private Tailscale host, WebAuthn relying party ID and origin, `garimpo_session`
  cookie and TOTP issuer. Plan passkey recovery before changing the relying party ID.
- [ ] Coordinate `argocd/apps/`, `apps/garimpo/` and `apps/garimpo-site/`. Check service DNS,
  selectors, network policies, sealed secrets, volume mounts, `projects.yaml`, batch jobs and
  worker deployments. Preserve the Postgres database, roles and backups in `apps/postgres/`.
- [ ] Check telemetry service names, metric prefixes, Alloy routing, Grafana dashboards and alerts,
  Sentinel issue markers, the `garimpo-mcp` realm, local orchestrator instructions and clone
  remotes.
- [ ] Smoke-test login, a PR, a push, worker pickup and deployment before removing old routes.
