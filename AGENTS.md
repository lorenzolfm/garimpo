# Agent Guide

This repository uses a Nix flake (`flake.nix`) as the single source of truth for
toolchains, dev commands (`dev`), git hooks, and CI checks.

## Environment and Git Hooks

Enter the Nix dev shell directly or via `direnv`:

```sh
nix develop
```

`.envrc` runs `use flake`, so loading the directory with `direnv` enters the same
`devShells.default` shell. Its `shellHook` automatically sets `core.hooksPath` to a
Nix-managed `pre-commit` hook inside verified `garimpo` checkouts without modifying
tracked files (preserving any custom non-Nix `core.hooksPath`, and using `--worktree`
when `extensions.worktreeConfig` is enabled on a linked worktree).

On `git commit`, the `pre-commit` hook runs in strict mode (`errexit`, `nounset`,
`pipefail`) using the active dev shell's `GARIMPO_DEV` (falling back to the hook's
pinned `dev`):

1. `dev fmt --check`
2. `dev lint`

Any non-zero exit code blocks the commit.

## Formatting

Format the entire repository (Rust, Nix, Protobuf, and `frontend/` via Prettier) and
verify line widths:

```sh
dev fmt
```

Check formatting without modifying files (also used by `nix fmt -- --check`):

```sh
dev fmt --check
```

`dev fmt` runs Prettier and `prettier-plugin-svelte` directly from the Nix-pinned
`frontend/package-lock.json` closure (`webDeps`), so formatting works without
`frontend/node_modules` and matches `checks.<sys>.webCheck`.

## Frontend Scripts

Scripts in `frontend/package.json` (run inside `frontend/` or with `npm --prefix frontend`
after installing dependencies once with `npm --prefix frontend ci`):

- `npm run proto`: generate TypeScript protobuf stubs into `frontend/src/lib/proto/`
- `npm run check`: run `npm run proto`, `svelte-kit sync`, and `svelte-check`
- `npm run test`: run `npm run proto`, `svelte-kit sync`, and `node --test`
- `npm run format`: run `prettier --write .`
- `npm run format:check`: run `prettier --check .`
- `npm run audit`: run `npm audit --package-lock-only`
- `npm run build`: run `npm run proto` and `vite build`

## Local Commands and CI Check Mapping

Run all flake checks together:

```sh
nix flake check
```

Each flake check and each extra step in `ci.toml` maps to a local command (replace `<sys>`
with your Nix system, for example `x86_64-linux` or `aarch64-darwin`):

- `lint`: everything that only reads the source and takes seconds, in one job, because each job
  waits for a slot of its own. The parts run side by side, and the report names each that failed.
  Build one alone with its name, for example `nix build .#checks.<sys>.lint.fmtNix`:
  - `actionlint`: `dev lint` (`actionlint` on `.github/workflows/*.{yml,yaml}`)
  - `deployScript` (x86_64 Linux): `nix/deploy.sh` and `nix/publish-batch-images.sh` against a fake
    homelab, registry and `image_deploy.py`, each with the secrets `ci.toml` gives it, and
    `scripts/evaluate-first.sh` against a fake `nix`
  - `devLint`: `dev lint --without-base` (every rule of `dev lint` that needs no base commit)
  - `fmtNix`: `dev fmt --check` (`nixfmt --check` on `*.nix`)
  - `fmtProto`: `dev fmt --check` (`buf format --diff --exit-code`)
  - `fmtRust`: `dev fmt --check` (`cargo fmt --all --check`)
  - `formatter`, `installGitHooks` and `preCommitHook`: `shellcheck` on the `garimpo-fmt` wrapper,
    the git hook installer and the `pre-commit` hook
  - `lineWidth`: `dev fmt --check` (100-char UTF-8 line width on tracked files)
  - `selectExpressionsAreOneValue`: forbids tuple `select_expression = (...)` in `.rs`
  - `shellcheck`: `dev lint` (`shellcheck` on `scripts/*.sh`)
  - `vulnixWhitelist`: `vulnix.toml` schema and 6-month expiry
  - `weeklyScript`: `scripts/weekly.sh` with fake `dev` and `nix`: which runs it skips, its retries,
    and the seed and command it reports
- `clippy`, `clippyFuzz` and `clippyIsolated`: `dev clippy` runs all three (the workspace, the fuzz
  targets, and each library crate on its own, with `-D warnings`)
- `migrations`: `nix build .#checks.<sys>.migrations` (up/down symmetry, `dev schema`,
  SQL rules)
- `shared-ci-*`: `nix flake check` (all six `prototypes/shared-ci` flake checks)
- `webCheck`: `npm --prefix frontend run check`, `npm --prefix frontend run format:check`,
  and `npm --prefix frontend test` (Svelte check, Prettier, and frontend tests)
- `workerDeploy`: `nix build .#checks.<sys>.workerDeploy` (CI worker and analyst deploy
  change detection and transitive crate coverage)
- `sentinelProbes`: `nix build .#checks.<sys>.sentinelProbes` (each metric probe of
  `examples/sentinel-homelab.toml` gives the answers that `sentinel/tests/probes.toml` expects, in
  `promtool` and `logcli`)
- `testOnlyQueries`: `nix build .#checks.<sys>.testOnlyQueries` (no test-only queries
  compiled without the `testing` feature)
- `runnerEntrypoint`: `nix build .#checks.<sys>.runnerEntrypoint` (`garimpo-job-run`
  entrypoint validation)
- `test`: `dev test` (`cargo nextest` on ephemeral Postgres, then doctests)
- `testPostgres`: `nix build .#checks.<sys>.testPostgres` (`nix/test-postgres.nix`
  harness self-test)
- `devShell`: `nix build .#checks.<sys>.devShell` (`devShells.default` input derivation, with `dev`
  and the git hooks)
- `darwinModule`: `nix build .#checks.<sys>.darwinModule` (`darwinModules.garimpo-worker`
  assertions and gate tests)
- `nixosModule` (Linux): `nix build .#checks.<sys>.nixosModule`
  (`nixosModules.garimpo-worker` assertions and gate tests)
- `nixosModuleBoot` (Linux): `nix build .#checks.<sys>.nixosModuleBoot` (boots a VM with the worker
  and builds through its `nix-daemon`; without `/dev/kvm` it emulates the CPU and is slower)
- `nixosWorkstationShare` (Linux): `nix build .#checks.<sys>.nixosWorkstationShare` (boots a VM with
  the real worker, its own Nix daemon and `scripts/fake-control-plane.py`: the owner's share of
  the CPU, build priority, memory limit and confinement; slower without `/dev/kvm`)
- `nixosWorkstationSteps` (Linux): `nix build .#checks.<sys>.nixosWorkstationSteps` (the same VM:
  the two budgets and shedding)
- `nixosWorkstationStops` (Linux): `nix build .#checks.<sys>.nixosWorkstationStops` (the same VM:
  a hard veto and `garimpo-worker-ctl`)
- `nixosWorkstationBatch` (Linux): `nix build .#checks.<sys>.nixosWorkstationBatch` (a VM with the
  real worker, its Podman and a private registry: confinement, limits and results of mutation runs)
- `server` (Linux): `nix build .#checks.<sys>.server` (everything that needs the server package, in
  one job, so that a run compiles it once). Build one part with its name, for example
  `nix build .#checks.<sys>.server.quickstart`:
  - `quickstart` boots two VMs and follows `docs/quickstart.md` with its own files and commands, the
    real server, web app and workers, and `scripts/fake-github.py`, up to a deploy with a secret.
    It is slower without `/dev/kvm`
  - `quickstartFlags` checks that each command, option, setting and worker module in
    `docs/quickstart.md` still exists
  - `serviceClosures` lists the service binaries and the web app, so their closures get cached
  - `deploy` (x86_64 Linux) is the deploy script with the four service images
- Flake assertions: `nix flake check` (`mutants.toml` vs `nextest.toml` timeout
  invariants)
- CI `dev deny`: `dev deny` (RustSec advisories, banned crates, allowed sources)
- CI `dev npm-audit`: `dev npm-audit` (npm advisories for `frontend/package-lock.json`)
- CI `jobs-ignore-commit`: `nix build .#lib.jobsIgnoreCommit.<sys>` (no job, and no part of `lint`
  or `server`, but `devLint` and `lineWidth` changes in another commit that changes only files that
  no job reads, and no Rust derivation changes without `frontend/`). It is a step and not a flake
  check because it evaluates the flake from a second tree that it writes to the store, which
  `nix flake check --no-build` can't do
- CI `filters`: `scripts/filters.sh` builds what is too slow for every run, so only pull requests
  that change how the checks are built, nightly runs and manual runs have it. It runs on the desktop
  (the label `big`), because garimpo doesn't count the memory of what a step builds:
  - `.#lib.jobsIgnoreCommit.<sys>.vmTests.{quickstart,worker}`: the same comparison for the VM tests
  - `.#lib.oneJobPerBuild.<sys>`: no two jobs compile the same derivation of the repository's code
  - `.#lib.filters.<sys>.<check>-without-<part>`: a check fails without each part of its files
- The `lint-base` step runs only the protocol and migration comparisons, with
  `dev lint --compare-only "$(git merge-base HEAD "$GARIMPO_BASE_SHA")"`. The base is a PR's
  target or the previous tip on a push. Without a base, the step exits successfully.
- CI `vulnix`: `dev vulnix` (runtime closure NVD vulnerability scan). It runs
  [weekly](docs/gitops-runbook.md#the-weekly-checks)
- CI `properties`: the `test` check on a random seed with 2048 base cases, also weekly. To replay a
  failure in the dev shell, copy the logged
  `PROPTEST_RNG_SEED=… PROPTEST_CASES=… dev test --profile sweep` command.
  The input `proptest_cases` of a manual run changes the count. It starts at the normal 256-case
  budget because tests check generated coverage. Some tests double the base count, so twice that
  count must fit in a `u32`.

Garimpo checks pull requests. The required `garimpo / all` includes the flake checks, the
`runnerEntrypoint` and `axe-core` packages, and the deny, npm-audit, lint-base and
jobs-ignore-commit steps. It counts a check that the pull request skips as passed.
On `main`, garimpo's `deploy` step publishes and deploys the images. GitHub Actions does it only
when somebody starts `ci.yml` by hand. No workflow may use a self-hosted runner.

### What each check reads

A pull request builds only the checks whose files it changes, because Nix has the others from an
earlier run. `nix/files.nix` lists the files of each check, program and image, in named parts.

- Add a new file to each list whose check reads it, or to `unread` if only `devLint` and `lineWidth`
  do. The evaluation stops at a file that no list has, and at a `.rs` file outside a crate's `src/`,
  `tests/` or `fuzz/fuzz_targets/`.
- A check must fail when a part of its files is missing. If it passes with less, a mistake in the
  list turns a test off and nobody sees it. `clippy`, `test` and `fmtRust` compare the integration
  tests that cargo sees with the repository's (`seesEveryTest` in `flake.nix`), and `failsWithout`
  is for a check that would find nothing to do. The `filters` step builds each check without each
  part.
- A program gets the code only of the crates in its closure (`nix/crate-dirs.nix`), the manifests of
  all, and an empty `src/lib.rs` for each other crate, because cargo wants a target in every member.
- Nothing that a check builds may name the commit. The images in the checks and in `server.deploy`
  carry a made-up one, and only the packages, which the deploy pushes, carry the real one
  (`shippedAt` in `flake.nix`).
- Two jobs may not compile the same derivation of the repository's code, except `ciWorker`, which
  the VM tests of the worker share with `server`: moving them into `server` would run them on every
  pull request. Jobs do share the builds of the dependencies, which rarely change.

### Checks that belong in `lint`

Every change builds `lint`, because `devLint` and `lineWidth` read almost the whole tree. Add a
check that only reads the source and takes seconds to its `checks` in `flake.nix`, not as a job of
its own. Give it `tools` and `text`, and `src` or `env` if it needs them. `nix/lint.nix` runs each
in its own process group, with its own `HOME` and only its `tools` in `PATH`.

- Keep out a check that compiles, starts Postgres or depends on timing, as `runnerEntrypoint` does.
  The checks beside it could make it fail.
- Report a mistake when the check runs, not in an `assert` or in the build of a tool. Those stop the
  whole `lint`, and nobody sees what the other checks found.
- `dev lint` runs its rules with the same `nix/side-by-side.nix`. Its last line must start with
  `dev lint: `, because `features/src/failures.rs` finds the cause of a failed job with it.

### Checks that a pull request can skip

A check that costs minutes and that a pull request rarely breaks has a list of `paths` under
`[nix.when]` in `ci.toml`. A pull request skips it, unless it changes one of the paths. A push to
`main`, a nightly run and a manual run never skip it, so the deploy still waits for it.

- `clippyIsolated`: the manifests, `clippy.toml`, the toolchain, the flake, `nix/side-by-side.nix`,
  and the lists of files in `nix/files.nix` and `nix/crate-dirs.nix`
- `clippyFuzz`: the same, and the code in `fuzz/`
- `nixosWorkstation*`: the whole worker crate, because most of it takes part in how the worker
  starts, stops or shares the machine, and the worker's Nix modules, protocol and dependencies

What only a skipped check finds shows up after the merge and stops the deploy, for example code of
one crate that compiles only because another crate turns a feature on. `dev clippy` runs the three
clippy checks locally, and `nix build .#checks.<sys>.<name>` runs any of them.

- Give no paths to a check that comes from the cache when its own files are the same, as
  `nixosModuleBoot` does. It costs nothing, and paths could only skip it by mistake.
- Prefer a directory, such as `worker/**`, to a list of its files. A new file then counts too.
- No step that runs on a pull request can need such a check, because garimpo would skip the step
  with it. `nix/deploy-gates.nix` checks this, that each name is a check or an extra output, and
  that each path matches a file.

Additional `dev` commands (`dev help` lists all):

- `dev check`: `cargo check --locked --all-targets --workspace`
- `dev schema`: regenerate `database/schema/src/schema.rs` from migrations
- `dev migrate`: run pending migrations on local Postgres
- `dev mutants`: run `cargo mutants` on nextest
- `dev fuzz <target | all>`: run `libFuzzer` against `fuzz/corpus`
- `dev publish`: push five images (`garimpo`, `-web`, `-worker`, `-analyst`, `-fuzz`) of a
  clean `HEAD` to GHCR, tagged with the commit. `HEAD` must match `origin/main` unless you pass
  `--allow-unpushed`. It is an emergency fallback and creates no provenance attestations

In a manual run of `ci.yml` on `main`, once `nix` passes, GitHub Actions publishes the four
homelab images with `nix-ci-publish` from `prototypes/shared-ci`, tagged `<commit>` and
`sha-<commit>`, plus `main` when the commit is still the branch tip. The `attest` job signs their
provenance. The `deploy` job deploys `garimpo` and `garimpo-web` through an auto-merged homelab
pull request, also pinning `garimpo-worker` and `garimpo-analyst` in the same pull request
whenever their build inputs changed since the commit in `apps/garimpo/worker.yaml` or
`analyst.yaml`. Without an `analyst.yaml` in homelab, it skips the analyst.

## Deploying from garimpo

On a push to `main`, the `deploy` step of `ci.toml` (`nix/deploy.sh`) pushes the four images that
homelab pins, uploads the server, the web app and the worker to the public cache
`garimpo.cachix.org`, and moves the pins in one pull request. Once a day, and in a manual run of
`main`, the `publish-batch-images` step (`nix/publish-batch-images.sh`) pushes `garimpo-fuzz` and
`garimpo-mutants`. [The runbook](docs/gitops-runbook.md#7-deploy-garimpo) says how the deploy
decides, what it builds, what happens when garimpo restarts itself, and how to deploy when garimpo
is broken.

- Add each new check, extra output and step that runs on a push to both `needs` lists. Add a
  package to `extra_outputs` if no gate builds it or its runtime closure needs a separate cache
  upload. garimpo itself fails the evaluation if `deploy` misses one, and `nix/deploy-gates.nix`
  also rejects unknown names and covers `publish-batch-images`, which never runs on a push. In the
  `server` check, `deploy` references all four service images and `serviceClosures` references the
  service binaries and web app. `devShell` references `dev`. The entrypoint check writes an empty
  file, so `runnerEntrypoint` has its own job. `nix/deploy-gates.nix` checks coverage by
  derivation path and rejects duplicate jobs when evaluating `server`, `deploy` or
  `publishBatchImages`. Every run evaluates `server`, so every run checks coverage. Listing checks
  must only need names. Forcing all derivation paths there makes each replacement evaluator repeat
  the work after hitting its memory limit. The `jobs-ignore-commit` step tests discovery in a tree
  without `frontend/`. Only `publishBatchImages` builds and tests the two batch images.
- Put each build that needs the server package in `serverBuilds` in `flake.nix`, not in a check or
  an extra output of its own. Two jobs can run on two machines, which don't share what a pull
  request builds, and each would compile the server. A small job is worse: garimpo gives it the
  few cores that it needed before, and jobs on the same machine wait while it compiles the server
  with them.
- A Rust derivation must not change with the commit or with files outside its sources, or each
  deploy compiles it again. The server reads its commit from `GARIMPO_COMMIT` when it starts. Add
  each new Rust build to `rustBuilds` in `flake.nix`, so that the `jobs-ignore-commit` step covers
  it.
- No step can have `allow_failure`: garimpo counts an allowed failure as passed. Besides these two
  steps, only a step that never runs on a push can have `when`. A weekly step has exactly
  `when.event = ["schedule", "workflow_dispatch"]`, and `filters` has `pull_request` too, with
  `when.paths`. garimpo skips a step when it skips one that the step needs, so no other step can
  need one of these.
- `[nix.when]` must let every check run on `main` for `schedule` and `workflow_dispatch`, because
  `publish-batch-images` needs all of them and garimpo leaves it out if it skips one.
  `nix/deploy-gates.nix` checks it.
- `when.event = ["schedule"]` matches every schedule, also the nightly one. A weekly step has to
  check the day itself, as `scripts/weekly.sh` does.
- `publish-batch-images` must never run on a push, and gets only the GHCR secrets. Both steps need
  the one deploy worker, so on a push each deploy would wait for it.
- `GARIMPO_PREPARE` in the `deploy` step is what the deploy worker builds
  [while the checks run](docs/design/012-prepare-commands.md), without the step's secrets. Whatever
  the deploy builds outside the closure of `.#deploy`, it builds after the checks.
- Both steps and `GARIMPO_PREPARE` build with `scripts/evaluate-first.sh`. `nix/deploy-gates.nix`
  checks all three commands word for word, because garimpo ignores a prepare command that fails.
  The deploy worker has no Nix daemon, so `nix run` and `nix build .#deploy` keep the evaluator's
  3 GiB until the build ends. The script evaluates in a process that exits, then builds the `.drv`
  by its path. `nix path-info --derivation` before `nix run` doesn't help: `nix run` needs
  attributes that it doesn't cache, and evaluates again.
- Every other step starts with `nix`, such as `nix develop . --command bash …`. The desktop's worker
  has no `bash` in its `PATH`, so a step that starts with it fails there before it runs.
  `nix/deploy-gates.nix` checks it.
- Don't pass `--cores` in `ci.toml`; the deploy worker's `/etc/nix/nix.conf` controls build
  parallelism. `nix/deploy-gates.nix` rejects `--cores` and `--option cores`.
- `eval_workers` times `max_memory_size_mib` in `ci.toml` must fit the `--memory-ceiling-mib` of
  every worker that evaluates garimpo, or that worker refuses the evaluation. Raise homelab-2's
  ceiling in homelab first. The `server` check alone needs about 4 GiB, because
  `nix/deploy-gates.nix` forces every check.
- `ci.yml` has its own copy of the worker's and the analyst's inputs. `workerDeploy` checks it.
  `nix/deploy.nix` derives them from the `Cargo.toml` files.

## The `database` Crates

One `rustc` compiled every query and needed 6.4 GiB, more than anything else in a deploy. So
`database` is three crates, and every other crate still names only `database`, which re-exports the
other two (`deny.toml` checks it):

- `database/schema` (`database_schema`): the generated `schema.rs`, the types, the SQL functions,
  and `joins.rs`. Only the crate that has the tables can say which of them a query may join, so
  each `pair_not_equal!` and `joinable!` goes there.
- `database/ci` (`database_ci`): the queries of runs, jobs, workers, placement, schedules and the
  Nix cache.
- `database`: all other queries, the doctests and the integration tests of all three.

## Repository Guardrails

- **No comments**: `dev lint` forbids comments in `.awk`, `.nix`, `.proto`, `.rs`,
  `.sh`, `.sql`, `.toml`, `.yaml`, `.yml`, `.env`, `.envrc`, and `.gitignore`
  (including inline bash strings in `.nix` and `run:` blocks in `.yml`).
- **Line width**: Keep tracked files at or under 100 UTF-8 characters per line
  (matching `rustfmt.toml` `max_width` and `frontend/.prettierrc` `printWidth`).
- **File extensions**: `dev lint` rejects tracked files whose extension or name is
  not listed in `nix/dev/commands/lint.nix`.
