> Historical design note imported from standalone `garimpo` (`37a48d5`). See ADR-003 (#29 / #34) for how this maps into the unified `garimpo` platform.

# Runner Job Entrypoint and OCI Contract

Records the container entrypoint wrapper (`garimpo-job-run`, packaged via
`nix/runner-entrypoint.nix` and exposed as `.#runnerEntrypoint` in `flake.nix`) that project
runner OCI images invoke to conform to `garimpo`'s `/data` storage layout and graceful stop
protocol (resolves issue #32; builds on
[`002-slots-and-runs.md`](./002-slots-and-runs.md),
[`003-artifacts-and-storage.md`](./003-artifacts-and-storage.md),
[`004-project-config.md`](./004-project-config.md), and
[`005-runner-and-isolation.md`](./005-runner-and-isolation.md)).

## 1. Purpose and Scope

Project repositories build their own minimal, non-root (`65532:65532`), zero-network OCI images
containing compiled libFuzzer binaries or a `cargo-mutants` workspace. Rather than reimplementing
`/data` directory creation, crash hashing/classification, atomic writes, corpus merging, and
`SIGTERM` forwarding in every repository, project flakes embed `garimpo`'s `.#runnerEntrypoint`
package and set `garimpo-job-run` as the container `Entrypoint`.

`garimpo-job-run` bundles Bash, coreutils, findutils, gnugrep and, on Linux, the ACL tools.
It uses `umask 077` and writes only under `$TMPDIR` and `$GARIMPO_DATA_DIR`.

When the Kubernetes worker and Job have different UIDs, the worker sets `GARIMPO_WORKER_UID`.
The entrypoint creates each temporary output with mode 0600 before copying bytes into it.
This keeps inherited ACLs from granting access even if the source is group-writable.
For crash inputs, `mutants.json`, `outcomes.json` and diffs, including snapshots, it then sets
a POSIX ACL before the atomic rename. The owner can read and write, the worker can read,
and the owning group and others have no access. The worker can traverse new diff directories.
It only counts corpus files and reads their sizes, so corpus contents and `missed.txt`
stay private to the Job.

See [runner isolation](005-runner-and-isolation.md) for volume setup. Rebuild project images
with the updated entrypoint. Older images ignore the UID and can leave private files behind.

## 2. Environment Variable Contract

`garimpo`'s `runner` (`runner::k8s_manifest` and `runner::local`) injects standard `GARIMPO_*`
environment variables into every Job container. `garimpo-job-run` validates every variable and path
segment **before** touching `/data` or spawning the target executable.

| Variable | Required | Default | Constraints |
| --- | --- | --- | --- |
| `GARIMPO_RUN_ID` | Yes | - | Path segment (`1..=255` B, `[A-Za-z0-9][A-Za-z0-9._-]*`, no `..`). |
| `GARIMPO_PROJECT` | Yes | - | Path segment for `project.slug` (no `..`, `/`, or whitespace). |
| `GARIMPO_TARGET` | Yes | - | Path segment; must not end with `-` (unambiguous crash names). |
| `GARIMPO_KIND` | Yes | - | `fuzz` or `mutation`. |
| `GARIMPO_COMMIT_SHA` | Yes\* | `GARIMPO_COMMIT_REF` | Segment; 7..=40 hex in `fuzz`, <=255 B. |
| `GARIMPO_DATA_DIR` | No | `/data` | Abs path (`<=4096` B), not `/`, disjoint from `TMPDIR`. |
| `GARIMPO_TIME_BUDGET_SECONDS` | Fuzz only | - | Positive integer (`^[1-9][0-9]*$`, <= 9 digits). |
| `GARIMPO_DICT_PATH` | Fuzz only, optional | - | Absolute path to a libFuzzer dictionary. |
| `GARIMPO_SEED_CORPUS_DIR` | No | - | Optional baked-in seed corpus dir; normalized abs path. |
| `GARIMPO_MUTATION_TOOL` | No | `cargo_mutants` | Mutation only: `cargo_mutants` or `stryker`. |
| `GARIMPO_MUTATION_DIR` | No | - | Stryker only: relative dir (`<= 256` B, no leading `/` or `..`). |
| `GARIMPO_WORKER_UID` | Kubernetes only | - | Worker UID in decimal, 1 through 4294967294. |
| `TMPDIR` | No | `/tmp` | Writable ephemeral abs path, disjoint from data dir. |

\*If `GARIMPO_COMMIT_SHA` is unset or empty, `garimpo-job-run` falls back to `GARIMPO_COMMIT_REF`
(emitted by `runner`) and applies the same validation rules. Explicitly empty `GARIMPO_DATA_DIR=""`
or `TMPDIR=""` is rejected rather than falling back to defaults.

Any validation failure prints a diagnostic to `stderr` and exits with code `64` without creating
any directory or file under `$GARIMPO_DATA_DIR`.

## 3. Invocation and Execution Modes

```text
garimpo-job-run [--] <target-command> [target-args...]
```

### Fuzz Mode (`GARIMPO_KIND=fuzz`)

1. Rejects any caller-supplied `-max_total_time` or `-artifact_prefix` flag so the wrapper-managed
   budget and crash staging directory cannot be overridden, and checks pre-I/O that
   `<target>-<commit>-slow_unit-<64-hex>` fits within 255 bytes.
2. Creates persistent `/data/projects/<project>/corpus/<target>` and
   `/data/projects/<project>/crashes/<run_id>`, plus an isolated per-run scratch directory
   (`$TMPDIR/garimpo-run.XXXXXX`) holding working corpus (`corpus/`) and crash staging (`crashes/`).
3. Reserves post-fuzz merge headroom inside `GARIMPO_TIME_BUDGET_SECONDS`
   (`reserve = min(30, budget / 10)`, `fuzz_budget = budget - reserve`) and executes the libFuzzer
   binary as:

   ```text
   <binary> <work-corpus> <persistent-corpus> [<seed-corpus>] \
     [-dict=<dictionary>] \
     -max_total_time=<fuzz_budget> \
     -artifact_prefix=$TMPDIR/garimpo-run.XXXXXX/crashes/ \
     [extra-args...]
   ```

   LibFuzzer reads seeds from `<persistent-corpus>` (and optional `<seed-corpus>` if present and
   distinct) while writing newly discovered inputs only to `<work-corpus>` in ephemeral `/tmp`.
   If the target sets `dictionary`, the runner supplies `GARIMPO_DICT_PATH`. The path must lead
   to a readable, nonempty regular file without symlinks in any component. A second `-dict`
   argument or an invalid path causes the entrypoint to exit with status 64.

   A watchdog enforces the time budget if the fuzzer outlives `fuzz_budget + grace` by sending
   `SIGTERM` and, if still alive after a short kill grace, `SIGKILL`, while stopping immediately
   when the child exits on its own. It bounds the run even when libFuzzer overruns
   `-max_total_time`, as on a slow seed corpus load, before the Job reaches its deadline. A
   child that honors the watchdog's `SIGTERM` (libFuzzer exits `72`) has spent its budget and
   exits `0`. A child killed by `SIGKILL` keeps its `137`.
   Output streams live to container logs while `tee` mirrors a bounded 1 MiB tail (`tail --bytes`)
   into a temporary log file so crash classification inspects the exact run tail without risking
   `/tmp` `emptyDir` exhaustion or hiding the child PID behind a pipeline.
4. After the fuzzer exits (normally, on crash, on budget watchdog, or after `SIGTERM`):
   - Every discovered regular file in `<run-tmp>/crashes/` is hashed via stdin (`sha256sum < file`),
     classified into a `CrashKind` compatible with `artifacts::libfuzzer::CrashArtifactName`, and
     copied atomically (same-filesystem temp file + `mv --force --no-target-directory`) into:

     ```text
     /data/projects/<project>/crashes/<run_id>/<target>-<commit>-<kind>-<sha256>
     ```

   - Classification checks libFuzzer filename prefixes first (`oom-*` -> `oom`,
     `timeout-*` -> `timeout`, `leak-*` -> `leak`, `slow-unit-*` -> `slow_unit`), then falls back
     to the captured log tail (`panicked at ` -> `panic`, AddressSanitizer / UBSan -> `asan`,
     libFuzzer OOM -> `oom`, libFuzzer timeout / `ALARM:` -> `timeout`, LeakSanitizer -> `leak`,
     otherwise `crash`), matching `artifacts::libfuzzer::parse_log`.
   - Every newly discovered regular file in `<work-corpus>` is hashed via stdin and atomically
     copied into `/data/projects/<project>/corpus/<target>/<sha256>` if not already present,
     stopping cleanly if the post-fuzz merge deadline (`budget + 15s`) is reached so corpus
     merging never pushes a Job into its Kubernetes `activeDeadlineSeconds`.

### Mutation Mode (`GARIMPO_KIND=mutation`)

`GARIMPO_MUTATION_TOOL` selects the mutation runner (defaults to `cargo_mutants` when unset so
existing images require no changes):

#### `cargo_mutants` (default)

1. Rejects any caller-supplied `-o` / `--output` flag (before `--`) so report routing cannot be
   redirected away from the wrapper.
2. Creates `/data/projects/<project>/reports/<run_id>` and an isolated per-run scratch directory
   (`$TMPDIR/garimpo-run.XXXXXX/mutants-out`).
3. Runs the configured mutation command with `--output <mutants-out>` inserted right after
   `cargo mutants` (for `cargo` or `*/cargo` followed by `mutants`) or right after the executable
   name (when invoked as `cargo-mutants ...`), so any `-- <cargo-test-args>` remain intact.
   For sharded `cargo mutants` runs outside diff mode, the wrapper first lists the target
   without the shard filter and saves the file, function, span and replacement of each mutant
   in `inventory.json`. The worker uploads this list alongside the report so garimpo can tell
   whether a survivor moved to another shard or disappeared. If listing fails or the compact
   inventory exceeds the 16 MiB artifact limit, the wrapper logs a warning and runs the shard
   without the inventory.
4. After the child exits (normally, with surviving mutants, or after `SIGTERM`), rejects any
   symlinked output files/directories, locates `outcomes.json` under `<mutants-out>/mutants.out/`
   (standard `cargo-mutants` layout) or `<mutants-out>/`, and atomically copies the candidate
   inventory (`mutants.json`), missed diffs (`diff/*` and non-hidden top-level `*.diff`),
   and `missed.txt` if present. It copies `outcomes.json` last into the report directory.

While the child runs, the wrapper also copies `mutants.json`, new diffs and `outcomes.json` to the
report directory: after 1 second, then 2, 4, 8 and 16 later, then every 32 seconds. It skips a JSON
file that `cargo-mutants` is still writing. A run that dies without a signal, for example because it is
out of memory or its machine loses power, thus keeps what it tested up to the last copy.

#### `stryker`

1. Rejects positional config files, `--`, and caller-supplied overrides that alter reporting,
   sandbox/temp paths, commands, plugins, timeouts, or logging (`--reporters`, `--jsonReporter*`,
   `--reportFileName`, `--inPlace`, `--tempDirName`, `--cleanTempDir`, `--configFile`,
   `-b`/`--buildCommand`, `--commandRunner*`, `--testRunner*`, `--checkerNodeArgs`,
   `--plugins`/`--appendPlugins`, `--timeout*`/`--dryRunTimeoutMinutes`, `--incremental*`,
   `--fileLogLevel`, `--dashboard*`).
2. Creates `/data/projects/<project>/reports/<run_id>` and isolated per-run scratch directories
   under `$TMPDIR/garimpo-run.XXXXXX` (`mutants-out` for the report and `stryker-tmp` for the
   sandbox) so Stryker runs cleanly on a read-only container root filesystem. If
   `GARIMPO_MUTATION_DIR` is set, verifies no symlink ancestors and enters that relative directory
   before invoking Stryker.
3. Generates an ESM wrapper config (`$TMPDIR/garimpo-run.XXXXXX/garimpo-stryker.config.mjs`) that
   loads any existing project Stryker config in the working directory and forces
   `reporters: ["json"]`, `jsonReporter.fileName` into `mutants-out/mutation-report.json`,
   `tempDirName` into `stryker-tmp`, `inPlace: false`, and `fileLogLevel: "off"`. Runs
   `stryker run <wrapper-config> --reporters json --tempDirName <stryker-tmp> --fileLogLevel off`
   followed by the allowed scope args, forwarding `SIGTERM` and `SIGINT` to the child.
4. After the child exits, rejects symlinked report outputs and atomically copies the generated JSON
   report to `/data/projects/<project>/reports/<run_id>/mutation-report.json` with the worker read
   ACL.

## 4. Graceful Stop Protocol

Per [`002-slots-and-runs.md`](./002-slots-and-runs.md), when a slot approaches `ends_at` or an
operator preempts a run, Kubernetes delivers `SIGTERM` to PID 1 (`garimpo-job-run`):

1. `garimpo-job-run` traps `SIGTERM` and `SIGINT`, immediately forwards the signal to the direct
   child process (`$child_pid`), and continues waiting in a loop until the child finishes flushing
   and actually terminates (handling Bash's `wait` interruption on trapped signals).
2. Once the child exits, the wrapper runs its full post-exit persistence step: harvesting any
   staged crash inputs and merging discovered corpus inputs (fuzz mode), or copying partial
   `outcomes.json` and diffs (mutation mode).
3. Ephemeral scratch directories under `$TMPDIR` are cleaned up on `EXIT`.

## 5. Exit Code Contract

| Exit code | Meaning |
| --- | --- |
| `0` | Target completed cleanly and all outputs were persisted to `$GARIMPO_DATA_DIR`. |
| `64` | Invalid env var, path/overlap, missing cmd, or flag override (pre-I/O). |
| `1` | Wrapper-side persistence failure (for example, failed atomic copy into `/data`). |
| `70`, `71`, `77` | Propagated libFuzzer status (timeout, OOM, crash) after persisting outputs. |
| `2`, `3`, `4` | Propagated `cargo-mutants` status (missed, timeout, baseline fail) after copy. |
| `126`, `127` | Target binary not executable or not found. |
| `130`, `143` | Target terminated by `SIGINT` / `SIGTERM` (or signal arrived before launch). |

Using `64` (`EX_USAGE`) for validation errors keeps wrapper misconfiguration unambiguous from
`cargo-mutants` exit code `2` (surviving mutants found).

## 6. Embedding `.#runnerEntrypoint` in Project Flakes

Project repositories such as `lorenzolfm/elo` add `garimpo` as a flake input and embed
`garimpo.packages.${system}.runnerEntrypoint` as their OCI image `Entrypoint`:

```nix
{
  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    garimpo.url = "github:lorenzolfm/garimpo";
  };

  outputs = { nixpkgs, garimpo, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
      entrypoint = garimpo.packages.${system}.runnerEntrypoint;
    in
    {
      packages.${system}.elo-fuzz-image = pkgs.dockerTools.buildLayeredImage {
        name = "ghcr.io/lorenzolfm/elo-fuzz";
        tag = "main";
        contents = [
          entrypoint
          fuzzTargetsPkg
          seedCorpusPkg
        ];
        config = {
          Entrypoint = [ "${entrypoint}/bin/garimpo-job-run" ];
          User = "65532:65532";
        };
      };
    };
}
```

The worker starts each fuzz binary through `garimpo-job-run` with the target's command-line
flags, seed corpus directory, and time budget.

### Running Elo mutation slots

Build the image from Garimpo on Linux, substituting the desired Elo commit for `REV`.

```sh
REV=db0e8ab9722a41e8207a36b318e62966b11ce22f
nix build --impure --expr "
  (builtins.getFlake (toString ./.)).lib.eloMutantsImage.x86_64-linux
    (builtins.getFlake \"github:lorenzolfm/elo/$REV\")"
```

The archive in `result` contains the workspace, vendored Cargo dependencies, compiler, linker,
cargo-mutants, nextest, test fixtures, and Elo's pinned Bitcoin Core tools. The build checks
offline dependency resolution and mutant discovery. Publish the archive under its revision tag
and set the image in Elo's `[[mutation_targets]]` entry to
`ghcr.io/lorenzolfm/elo-mutants:<revision>`.
Use the [Elo example](../../examples/elo-garimpo.toml) for the package, scope and limits.
The worker runs the source in the image. Rebuild and update the tag when changing revisions.

After syncing the config, book a **Mutation** slot on **Schedule**. The worker runs
`garimpo-job-run cargo mutants --package elo --jobs 1 -- --test-threads=2` with Cargo offline.
Two test threads keep Elo's slow simulation tests under their nextest timeout on two CPUs.
Podman uses `--network=none`. Kubernetes requires the batch namespace's deny-egress policy
described in [runner isolation](005-runner-and-isolation.md). Both use a read-only root and a
writable memory-backed scratch volume for mutation builds: 2 GiB by default, and on Podman as much
as the target's `memory_mib` if that is more. What a build writes there counts against `memory_mib`.

Open the linked run or the project's **Mutants** tab for counts, surviving diffs and the
comparison with the previous result for the target. A stopped job reports `incomplete` and says what
stopped it.
The numerator counts finished mutant scenarios, excluding the baseline. The denominator
comes from `mutants.json` and displays as `?` if discovery was interrupted. An untested
mutant is never counted as caught. The worker uploads the original `outcomes.json` when
available and a separate `report.json` containing the surviving diffs.

## 7. Automated Verification

`checks.<system>.runnerEntrypoint` (defined in `nix/runner-entrypoint.nix` and exposed in
`flake.nix`) exercises `garimpo-job-run` in a sandboxed temporary `/data` directory against mock
libFuzzer and `cargo-mutants` executables, verifying:

- Normal fuzz completion, libFuzzer argument forwarding, and content-addressed corpus merging.
- Crash SHA-256 hashing, `<target>-<commit>-<kind>-<sha256>` naming across `crash`, `panic`,
  `asan`, `oom`, `timeout`, `leak`, and `slow_unit`, and `GARIMPO_COMMIT_REF` fallback.
- `SIGTERM` forwarding and post-signal flush persistence for both fuzz and mutation modes.
- `outcomes.json`, `missed.txt`, and `diff/*` atomic placement for both `cargo mutants ...`
  (nested `mutants.out/`) and direct `cargo-mutants` (flat) layouts.
- Strict rejection (exit `64`, zero writes to `/data`) of path traversal, slashes, whitespace,
  invalid kinds, non-hex fuzz commits, overlong crash names, empty or overlapping directories,
  zero budgets, missing/empty/flag commands, and `-max_total_time`/`-artifact_prefix`/`--output`
  overrides, plus exit `1` rejection of symlinked mutation outputs.

The Linux `nixosWorkstationBatch` VM also runs the entrypoint as UID 65532 and checks that
UID 1001 can read the crash payload and mutation results without write access to the files.
