{
  description = "garimpo: self-hosted Rust + Nix CI, fuzzing, and binary cache platform";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    rust-overlay.inputs.nixpkgs.follows = "nixpkgs";
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    inputs@{
      self,
      nixpkgs,
      rust-overlay,
      crane,
      ...
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];

      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
      inherit (cargoToml.package) version;

      ci = builtins.fromTOML (builtins.readFile ./ci.toml);

      sharedCi = (import ./prototypes/shared-ci/flake.nix).outputs {
        inherit nixpkgs;
      };

      build =
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
            config.allowUnfreePredicate = package: nixpkgs.lib.getName package == "claude-code";
          };

          toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

          craneLib = ((crane.mkLib pkgs).overrideToolchain toolchain).overrideScope (
            _: prev: { writeTOML = prev.writeTOMLViaRemarshal; }
          );

          files = import ./nix/files.nix {
            inherit (pkgs) lib;
            root = ./.;
          };
          inherit (files) sources;

          onlyCratesOf = package: src: {
            inherit src;
            postPatch = ''
              for crate in ${pkgs.lib.escapeShellArgs (files.cratesOutside package)}; do
                mkdir --parents "$crate/src"
                touch "$crate/src/lib.rs"
              done
            '';
          };

          integrationTests = pkgs.writeText "garimpo-integration-tests" (
            pkgs.lib.concatMapStrings (file: "${file}\n") (
              pkgs.lib.sort builtins.lessThan files.integrationTests
            )
          );
          seesEveryTest = ''
            cargo metadata --no-deps --offline --format-version 1 |
              ${pkgs.lib.getExe pkgs.jq} --raw-output '
                (.workspace_root + "/") as $root
                | .packages[].targets[] | select(.kind == ["test"])
                | "./" + (.src_path | ltrimstr($root))
              ' | LC_ALL=C sort > "$NIX_BUILD_TOP/integration-tests"
            if ! diff -u ${integrationTests} "$NIX_BUILD_TOP/integration-tests"; then
              echo "cargo sees other integration tests here than the repository holds" >&2
              exit 1
            fi
          '';

          buildTools = [
            toolchain
            pkgs.coreutils
            pkgs.protobuf
            pkgs.stdenv.cc
          ];

          postgres = import ./nix/postgres.nix { inherit pkgs; };

          testRun = "--workspace";

          testThreadsMin = 8;

          doctestLimit = "timeout 10m";

          testPostgres = import ./nix/test-postgres.nix { inherit pkgs postgres; };

          sandboxTestPostgres = testPostgres {
            directory = ''"$NIX_BUILD_TOP/test-postgres"'';
          };

          onTestPostgres = command: ''
            run_lock="$(test-postgres run-lock)"
            run_dir="$(${pkgs.coreutils}/bin/dirname "$run_lock")"
            run_uid="$(${pkgs.coreutils}/bin/id -u)"
            run_acquired=false
            for ((run_attempt = 0; run_attempt < 4; run_attempt++)); do
              DATABASE_URL="$(test-postgres up)"
              run_dir_identity="$(${pkgs.coreutils}/bin/stat --format='%F %u %a %d:%i' \
                "$run_dir" 2>/dev/null || true)"
              if [[ "$run_dir_identity" != "directory $run_uid 700 "* ]]; then
                continue
              fi
              if [ -L "$run_lock" ] || [ ! -f "$run_lock" ]; then
                continue
              fi
              run_identity="$(${pkgs.coreutils}/bin/stat --format='%d:%i' \
                "$run_lock" 2>/dev/null || true)"
              if [ -z "$run_identity" ]; then
                continue
              fi
              if ! { exec 6< "$run_lock"; } 2>/dev/null; then
                continue
              fi
              if ! ${pkgs.lib.getExe pkgs.flock} --shared --timeout 120 6; then
                exec 6<&-
                echo "test Postgres run lock timed out after 120 seconds" >&2
                exit 1
              fi
              run_after_dir="$(${pkgs.coreutils}/bin/stat --format='%F %u %a %d:%i' \
                "$run_dir" 2>/dev/null || true)"
              run_after_lock="$(${pkgs.coreutils}/bin/stat --format='%d:%i' \
                "$run_lock" 2>/dev/null || true)"
              if [ "$run_after_dir" = "$run_dir_identity" ] \
                && [ "$run_after_lock" = "$run_identity" ]; then
                run_acquired=true
                break
              fi
              exec 6<&-
            done
            if [ "$run_acquired" != true ]; then
              echo "test Postgres was removed during startup" >&2
              exit 1
            fi
            export DATABASE_URL PGREQUIREAUTH=none

            status=0
            {
              ${pkgs.lib.trim command}
            } 6<&- || status=$?
            test-postgres ssi-check 6<&- || status=$?
            exec 6<&-
            if [ "$status" -ne 0 ]; then
              exit "$status"
            fi
          '';

          common = {
            pname = "garimpo";
            inherit version;
            src = sources.workspace;
            strictDeps = true;
            nativeBuildInputs = [ pkgs.protobuf ];
            nativeCheckInputs = [ pkgs.cargo-nextest ];
          };

          ciServerArgs = "--package garimpo --bin garimpo";
          ciWorkerArgs = "--package garimpo-worker --bin garimpo-worker";
          ciAnalystArgs = "--package garimpo-analyst --bin garimpo-analyst";

          deps = craneLib.buildDepsOnly (
            common
            // {
              buildPhaseCargoCommand = ''
                cargoWithProfile build --locked ${ciServerArgs}
                cargoWithProfile build --locked ${ciWorkerArgs}
                cargoWithProfile build --locked ${ciAnalystArgs}
              '';
              doCheck = false;
            }
          );

          testProfile = {
            CARGO_PROFILE = "";
            CARGO_PROFILE_DEV_DEBUG = "none";
          };

          testDeps = craneLib.buildDepsOnly (
            common
            // testProfile
            // {
              pname = "garimpo-test";
              buildPhaseCargoCommand = "cargoWithProfile test --no-run --locked ${testRun}";
              doCheck = false;
            }
          );

          testedOn =
            testRun:
            assert pkgs.lib.assertMsg (
              builtins.isInt testThreadsMin && testThreadsMin >= 1
            ) "testThreadsMin must be a positive integer";
            craneLib.mkCargoDerivation (
              common
              // testProfile
              // {
                pnameSuffix = "-tested";
                src = sources.test;
                cargoArtifacts = testDeps;
                doCheck = true;
                doInstallCargoArtifacts = false;
                nativeBuildInputs = common.nativeBuildInputs ++ [ pkgs.cargo-nextest ];
                nativeCheckInputs = [
                  sandboxTestPostgres
                  pkgs.git
                  pkgs.nix
                ];

                __darwinAllowLocalNetworking = true;

                NEXTEST_PROFILE = "ci";
                NEXTEST_SHOW_PROGRESS = "counter";
                buildPhaseCargoCommand = ''
                  ${seesEveryTest}
                  if ! grep --quiet '^PROPTEST_RNG_SEED = ' .cargo/config.toml; then
                    echo "without a seed in .cargo/config.toml, each build tests other cases" >&2
                    exit 1
                  fi
                  cargo nextest run --no-run --locked ${testRun}
                '';
                checkPhaseCargoCommand = ''
                  cpus="$(nproc)"
                  if [[ ! "$cpus" =~ ^[1-9][0-9]*$ ]]; then
                    echo "nproc returned a non-positive CPU count: '$cpus'" >&2
                    exit 1
                  fi

                  build_cores="''${NIX_BUILD_CORES:-}"
                  if [[ ! "$build_cores" =~ ^[1-9][0-9]*$ ]]; then
                    echo "NIX_BUILD_CORES is not a positive integer: '$build_cores'" >&2
                    exit 1
                  fi

                  test_threads="$build_cores"
                  if [ "$test_threads" -lt ${toString testThreadsMin} ]; then
                    test_threads=${toString testThreadsMin}
                  fi
                  if [ "$test_threads" -gt "$cpus" ]; then
                    test_threads="$cpus"
                  fi
                  if [ "$test_threads" -lt 1 ]; then
                    echo "test_threads ($test_threads) must be at least 1" >&2
                    exit 1
                  fi
                  if [ "$test_threads" -gt "$cpus" ]; then
                    echo "test_threads ($test_threads) exceeds cpus ($cpus)" >&2
                    exit 1
                  fi

                  (
                    trap 'test-postgres remove' EXIT

                    ${onTestPostgres ''
                      cargo nextest run --test-threads "$test_threads" --locked ${testRun}
                    ''}
                  )

                  ${doctestLimit} cargo test --doc --locked ${testRun}
                '';
              }
            );
          tested = testedOn testRun;

          ciServer = craneLib.buildPackage (
            common
            // onlyCratesOf "garimpo" sources.server
            // {
              cargoArtifacts = deps;
              cargoExtraArgs = "--locked ${ciServerArgs}";
              doCheck = false;

              meta = {
                description = "Self-hosted Rust + Nix CI, fuzzing, and binary cache platform";
                homepage = "https://github.com/lorenzolfm/garimpo";
                license = pkgs.lib.licenses.asl20;
                mainProgram = "garimpo";
                platforms = systems;
              };
            }
          );

          workerBuild = import ./nix/worker-build.nix { source = sources.workerBuild; };

          ciWorker = craneLib.buildPackage (
            common
            // onlyCratesOf "garimpo-worker" sources.worker
            // {
              pname = "garimpo-worker";
              cargoArtifacts = deps;
              GARIMPO_WORKER_BUILD = workerBuild;
              cargoExtraArgs = "--locked ${ciWorkerArgs}";
              doCheck = false;

              meta = {
                description = "Standalone black-box worker agent for the garimpo compute platform";
                homepage = "https://github.com/lorenzolfm/garimpo";
                license = pkgs.lib.licenses.asl20;
                mainProgram = "garimpo-worker";
                platforms = systems;
              };
            }
          );

          ciAnalyst = craneLib.buildPackage (
            common
            // onlyCratesOf "garimpo-analyst" sources.analyst
            // {
              pname = "garimpo-analyst";
              cargoArtifacts = deps;
              cargoExtraArgs = "--locked ${ciAnalystArgs}";
              doCheck = false;

              meta = {
                description = "Pull-based runner that analyzes projects for garimpo";
                homepage = "https://github.com/lorenzolfm/garimpo";
                license = pkgs.lib.licenses.asl20;
                mainProgram = "garimpo-analyst";
                platforms = systems;
              };
            }
          );

          binary = pkgs.lib.getExe ciServer;

          checkImage =
            name: unchecked: allowed:
            let
              validAllowed =
                builtins.isList allowed
                && allowed != [ ]
                && pkgs.lib.all (
                  path:
                  builtins.isString path
                  && pkgs.lib.hasPrefix "/" path
                  && !(pkgs.lib.hasSuffix "/" path)
                  && !(pkgs.lib.hasInfix "\n" path)
                ) allowed
                && builtins.length (pkgs.lib.unique allowed) == builtins.length allowed;
              allowedList = pkgs.lib.concatMapStrings (path: "${path}\n") (
                pkgs.lib.sort builtins.lessThan allowed
              );
              allowedFile = pkgs.writeText "${name}-allowed" allowedList;
            in
            assert pkgs.lib.assertMsg validAllowed
              "checkImage ${name}: allowed must be a non-empty list of unique absolute file paths";
            pkgs.runCommand name
              {
                nativeBuildInputs = [
                  pkgs.coreutils
                  pkgs.diffutils
                  pkgs.gnugrep
                  pkgs.gnutar
                  pkgs.gzip
                  pkgs.jq
                ];
              }
              ''
                set -euo pipefail

                tar --extract --gzip --file ${unchecked}

                manifest_ok='type == "array" and length == 1'
                manifest_ok+=' and (.[0].Config | type == "string" and length > 0)'
                manifest_ok+=' and (.[0].Layers | type == "array" and length > 0)'
                if ! jq -e "$manifest_ok" manifest.json >/dev/null; then
                  echo "the image manifest.json is missing expected Config or Layers" >&2
                  exit 1
                fi

                config=$(jq -r '.[0].Config' manifest.json)
                user=$(jq -r '.config.User // ""' "$config")
                case "''${user%%:*}" in
                  "" | 0 | root)
                    echo "the image would run as root" >&2
                    exit 1
                    ;;
                esac

                entrypoint=$(jq -r '(.config.Entrypoint // [])[0] // ""' "$config")
                if [ -z "$entrypoint" ]; then
                  echo "the image has no Entrypoint program" >&2
                  exit 1
                fi
                entrypoint_status=0
                grep --quiet --line-regexp --fixed-strings --file=${allowedFile} \
                  <<<"$entrypoint" || entrypoint_status=$?
                case "$entrypoint_status" in
                  0) ;;
                  1)
                    echo "the image Entrypoint '$entrypoint' is not in the allowlist" >&2
                    exit 1
                    ;;
                  *) exit "$entrypoint_status" ;;
                esac

                : > files
                while IFS= read -r layer; do
                  tar --list --absolute-names --file "$layer" >> files
                done < <(jq -r '.[0].Layers[]' manifest.json)
                wait "$!"

                grep_status=0
                grep --extended-regexp '(^|/)s?bin/.' files > raw-programs || grep_status=$?
                case "$grep_status" in
                  0) ;;
                  1)
                    echo "the image holds no programs matching (^|/)s?bin/." >&2
                    exit 1
                    ;;
                  *) exit "$grep_status" ;;
                esac

                LC_ALL=C sort --unique raw-programs > actual-programs
                LC_ALL=C sort --unique ${allowedFile} > expected-programs
                if ! diff --unified expected-programs actual-programs >&2; then
                  echo "the image programs differ from the allowlist above" >&2
                  exit 1
                fi

                ln --symbolic ${unchecked} "$out"
              '';

          workerDeploy = import ./nix/worker-deploy-check.nix {
            inherit pkgs;
            root = ./.;
          };

          weeklyScript = import ./nix/weekly-check.nix {
            inherit pkgs;
            root = ./.;
          };

          sentinelProbes = import ./nix/sentinel-probes.nix {
            inherit pkgs;
            root = ./.;
          };

          clippyRun = "--all-targets --workspace";

          clippyFuzzRun = "-p fuzz --features libfuzzer --lib --bins";

          isolatedCrates =
            let
              inherit (pkgs) lib;
              inherit (lib) assertMsg;
              members = cargoToml.workspace.members or null;
              isRelativeMember =
                member:
                builtins.isString member
                && builtins.match ".*[*?[].*" member == null
                && lib.all (segment: segment != "" && segment != "..") (lib.splitString "/" member);
              memberDirs = lib.unique (lib.optional (cargoToml ? package) "." ++ members);
              crateFromMember =
                member:
                let
                  dir = if member == "." then ./. else ./. + "/${member}";
                  file = "${member}/Cargo.toml";
                  manifestPath = dir + "/Cargo.toml";
                  manifest = builtins.fromTOML (builtins.readFile manifestPath);
                  package = manifest.package or null;
                  name = package.name or null;
                  autolib = package.autolib or true;
                  hasExplicitLib = manifest ? lib;
                  hasLib = hasExplicitLib || (autolib && builtins.pathExists (dir + "/src/lib.rs"));
                in
                assert assertMsg (builtins.pathExists manifestPath)
                  "Cargo.toml: workspace member '${member}' has no Cargo.toml";
                assert assertMsg (builtins.isAttrs package) "${file}: missing [package] table";
                assert assertMsg (builtins.isString name) "${file}: missing package.name";
                assert assertMsg (
                  builtins.match "[A-Za-z_][A-Za-z0-9_-]*" name != null
                ) "${file}: invalid package.name '${name}'";
                assert assertMsg (builtins.isBool autolib) "${file}: package.autolib isn't a bool";
                assert assertMsg (
                  !hasExplicitLib || builtins.isAttrs manifest.lib
                ) "${file}: [lib] must be a table";
                lib.optional hasLib name;
              crates = builtins.concatMap crateFromMember memberDirs;
            in
            assert assertMsg (builtins.isList members) "Cargo.toml: workspace.members not a list";
            assert assertMsg (members != [ ]) "Cargo.toml: workspace.members must not be empty";
            assert assertMsg (lib.all isRelativeMember members)
              "Cargo.toml: workspace.members entries must be explicit relative paths without globs";
            assert assertMsg (
              crates != [ ]
            ) "Cargo.toml: no workspace member has a library target for isolated clippy";
            assert assertMsg (
              builtins.length (lib.unique crates) == builtins.length crates
            ) "Cargo.toml: duplicate package names in isolatedCrates";
            crates;

          clippyGated = command: ''
            clippy_log="$(mktemp)"
            { ${pkgs.lib.trim command} 2>&1 1>&3 | tee "$clippy_log" >&2; } 3>&1
            if grep --quiet --extended-regexp 'clippy\.toml:[0-9]+:[0-9]+' "$clippy_log"; then
              echo "clippy.toml has a path above that clippy can't resolve, so its lint is off" >&2
              rm -f "$clippy_log"
              exit 1
            fi
            rm -f "$clippy_log"
          '';

          clippyRuns = {
            clippy = command: command clippyRun;
            clippyFuzz = command: command clippyFuzzRun;
            clippyIsolated = command: ''
              for crate in ${pkgs.lib.escapeShellArgs isolatedCrates}; do
                ${command ''-p "$crate" --lib''}
              done
            '';
          };

          eachClippyRun =
            command: pkgs.lib.concatLines (map (run: run command) (pkgs.lib.attrValues clippyRuns));

          cargoCheck = run: "cargoWithProfile check --locked ${run}";

          gatedClippy = run: clippyGated "cargoWithProfile clippy --locked ${run} -- -D warnings";

          clippyIsolatedWorkersMax = 4;

          clippyIsolated =
            assert pkgs.lib.assertMsg (
              builtins.isInt clippyIsolatedWorkersMax && clippyIsolatedWorkersMax >= 1
            ) "clippyIsolatedWorkersMax must be a positive integer";
            ''
              (
                set -o pipefail
                build_cores="''${NIX_BUILD_CORES:-}"
                if [[ ! "$build_cores" =~ ^[1-9][0-9]*$ ]]; then
                  echo "NIX_BUILD_CORES is not a positive integer: '$build_cores'" >&2
                  exit 1
                fi

                crates=(${pkgs.lib.escapeShellArgs isolatedCrates})
                crate_count="''${#crates[@]}"
                if [ "$crate_count" -lt 1 ]; then
                  echo "clippyIsolated has no crates to check" >&2
                  exit 1
                fi

                workers_max=${toString clippyIsolatedWorkersMax}
                worker_count="$build_cores"
                if [ "$worker_count" -gt "$workers_max" ]; then
                  worker_count="$workers_max"
                fi
                if [ "$worker_count" -gt "$crate_count" ]; then
                  worker_count="$crate_count"
                fi
                worker_jobs=$((build_cores / worker_count))

                if [ "$worker_count" -lt 1 ]; then
                  echo "worker_count ($worker_count) must be at least 1" >&2
                  exit 1
                fi
                if [ "$worker_count" -gt "$workers_max" ]; then
                  echo "worker_count ($worker_count) exceeds workers_max ($workers_max)" >&2
                  exit 1
                fi
                if [ "$worker_count" -gt "$crate_count" ]; then
                  echo "worker_count ($worker_count) exceeds crate_count ($crate_count)" >&2
                  exit 1
                fi
                if [ "$worker_count" -gt "$build_cores" ]; then
                  echo "worker_count ($worker_count) exceeds build_cores ($build_cores)" >&2
                  exit 1
                fi
                if [ "$worker_jobs" -lt 1 ]; then
                  echo "worker_jobs ($worker_jobs) must be at least 1" >&2
                  exit 1
                fi
                if [ $((worker_count * worker_jobs)) -gt "$build_cores" ]; then
                  echo "worker_count * worker_jobs exceeds build_cores ($build_cores)" >&2
                  exit 1
                fi

                base_target="''${CARGO_TARGET_DIR:-target}"
                if [ ! -d "$base_target" ]; then
                  echo "clippyIsolated base_target '$base_target' is not a directory" >&2
                  exit 1
                fi
                if [ -L "$base_target" ]; then
                  echo "clippyIsolated base_target '$base_target' must not be a symlink" >&2
                  exit 1
                fi
                if [ "$worker_count" -gt 1 ]; then
                  if [ -z "''${NIX_BUILD_TOP:-}" ]; then
                    echo "clippyIsolated requires NIX_BUILD_TOP to be set" >&2
                    exit 1
                  fi
                  if [ ! -d "$NIX_BUILD_TOP" ]; then
                    echo "clippyIsolated NIX_BUILD_TOP '$NIX_BUILD_TOP' is not a directory" >&2
                    exit 1
                  fi
                fi

                worker_root=""

                ${import ./nix/side-by-side.nix}

                cleanup_clippy_isolated() {
                  local pid
                  stop_the_rest
                  for pid in "''${pids[@]}"; do
                    wait "$pid" 2>/dev/null || true
                  done
                  if [ -n "$worker_root" ]; then
                    rm -rf -- "$worker_root"
                  fi
                }
                trap cleanup_clippy_isolated EXIT

                if [ "$worker_count" -gt 1 ]; then
                  worker_root="$(
                    mktemp --directory --tmpdir="$NIX_BUILD_TOP" clippy-isolated.XXXXXX
                  )"
                  for ((worker_index = 1; worker_index < worker_count; worker_index++)); do
                    target_dir="$worker_root/target-$worker_index"
                    cp --archive --reflink=auto -- "$base_target" "$target_dir"
                  done
                fi

                run_worker() {
                  if [ "$#" -lt 2 ]; then
                    echo "run_worker requires a target_dir and at least one crate" >&2
                    exit 1
                  fi
                  local target_dir="$1"
                  shift
                  if [ ! -d "$target_dir" ]; then
                    echo "run_worker target_dir '$target_dir' is not a directory" >&2
                    exit 1
                  fi
                  if [[ ! "''${worker_jobs:-}" =~ ^[1-9][0-9]*$ ]]; then
                    echo "run_worker worker_jobs is not a positive integer" >&2
                    exit 1
                  fi
                  local crate
                  clippy_log=""
                  trap 'if [ -n "''${clippy_log:-}" ]; then rm -f -- "$clippy_log"; fi' EXIT
                  export CARGO_TARGET_DIR="$target_dir"
                  export CARGO_BUILD_JOBS="$worker_jobs"
                  for crate in "$@"; do
                    ${gatedClippy ''-p "$crate" --lib''}
                  done
                }

                dispatched_crate_count=0
                for ((worker_index = 0; worker_index < worker_count; worker_index++)); do
                  shard=()
                  crate_index="$worker_index"
                  while [ "$crate_index" -lt "$crate_count" ]; do
                    shard+=("''${crates[crate_index]}")
                    crate_index=$((crate_index + worker_count))
                  done
                  if [ "''${#shard[@]}" -lt 1 ]; then
                    echo "worker-$worker_index received an empty crate shard" >&2
                    exit 1
                  fi
                  dispatched_crate_count=$((dispatched_crate_count + ''${#shard[@]}))
                  if [ "$worker_index" -eq 0 ]; then
                    target_dir="$base_target"
                  else
                    target_dir="$worker_root/target-$worker_index"
                  fi
                  start "worker-$worker_index" run_worker "$target_dir" "''${shard[@]}"
                done

                if [ "$dispatched_crate_count" -ne "$crate_count" ]; then
                  echo "dispatched $dispatched_crate_count crates, expected $crate_count" >&2
                  exit 1
                fi

                finish "these clippyIsolated workers failed"
              )
            '';

          testOnlyQueriesRun = "--package garimpo --lib --bins";

          checkedDeps = craneLib.buildDepsOnly (
            common
            // {
              pname = "garimpo-checked";
              buildPhaseCargoCommand = ''
                ${eachClippyRun cargoCheck}
                ${cargoCheck testOnlyQueriesRun}
              '';
              doCheck = false;
            }
          );

          clippyChecks = pkgs.lib.mapAttrs (
            name: run:
            let
              part = pkgs.lib.toLower (pkgs.lib.removePrefix "clippy" name);
              from = if name == "clippyFuzz" then onlyCratesOf "fuzz" else src: { inherit src; };
              command = if name == "clippyIsolated" then clippyIsolated else run gatedClippy;
            in
            craneLib.cargoClippy (
              common
              // from sources.${name}
              // {
                pname = common.pname + pkgs.lib.optionalString (part != "") "-${part}";
                cargoArtifacts = checkedDeps;
                buildPhase = ''
                  runHook preBuild
                  ${pkgs.lib.optionalString (files.reads.${name} ? tests) seesEveryTest}
                  ${command}
                  runHook postBuild
                '';
                doCheck = false;
                doInstallCargoArtifacts = false;
              }
            )
          ) clippyRuns;

          testOnlyQueries = craneLib.mkCargoDerivation (
            common
            // onlyCratesOf "garimpo" sources.testOnlyQueries
            // {
              pnameSuffix = "-test-only-queries";
              cargoArtifacts = checkedDeps;
              nativeBuildInputs = common.nativeBuildInputs ++ [
                (import ./nix/test-only-queries.nix {
                  inherit pkgs testOnlyQueriesRun;
                })
              ];
              buildPhaseCargoCommand = "test-only-queries";
              doCheck = false;
              doInstallCargoArtifacts = false;
            }
          );

          failsWithout = name: ''
            if [ -z "$(find . -type f -name '${name}' -print -quit)" ]; then
              echo "there is no ${name} here to check" >&2
              exit 1
            fi
          '';

          fmtRust = {
            tools = [
              toolchain
              pkgs.coreutils
              pkgs.diffutils
            ];
            src = sources.fmtRust;
            text = ''
              ${seesEveryTest}
              cargo fmt --all --check
            '';
          };

          fmtNix = {
            tools = [
              pkgs.findutils
              pkgs.nixfmt
            ];
            src = sources.fmtNix;
            text = ''
              ${failsWithout "*.nix"}
              find . -name '*.nix' -exec nixfmt --check {} +
            '';
          };

          shellcheck = {
            tools = [
              pkgs.findutils
              pkgs.shellcheck
            ];
            src = sources.shellcheck;
            text = ''
              ${failsWithout "*.sh"}
              find . -type f -name '*.sh' -exec shellcheck -- {} +
            '';
          };

          actionlint = {
            tools = [
              pkgs.actionlint
              pkgs.findutils
            ];
            src = sources.actionlint;
            text = ''
              mapfile -d "" workflow_files < <(
                find .github/workflows -type f \( -name '*.yml' -o -name '*.yaml' \) -print0
              )
              wait "$!"
              if [ "''${#workflow_files[@]}" -eq 0 ]; then
                echo "there is no workflow under .github/workflows/ to check" >&2
                exit 1
              fi
              actionlint -- "''${workflow_files[@]}"
            '';
          };

          fmtProto = {
            tools = [ pkgs.buf ];
            src = sources.fmtProto;
            text = "buf format --diff --exit-code";
          };

          rustfmtConfig = builtins.fromTOML (builtins.readFile ./rustfmt.toml);
          width = rustfmtConfig.max_width;

          mutantsConfig = builtins.fromTOML (builtins.readFile ./.cargo/mutants.toml);
          mutantTimeoutSeconds =
            assert pkgs.lib.assertMsg (
              mutantsConfig ? minimum_test_timeout
            ) ".cargo/mutants.toml: minimum_test_timeout is not set";
            mutantsConfig.minimum_test_timeout;
          nextestConfig = builtins.fromTOML (builtins.readFile ./.config/nextest.toml);
          nextestDefault = nextestConfig.profile.default;
          wholeSeconds =
            file: name: duration:
            let
              seconds = builtins.match "([0-9]+)s" duration;
            in
            assert pkgs.lib.assertMsg (
              seconds != null
            ) "${file}: ${name}, ${duration}, is not in whole seconds";
            pkgs.lib.toInt (builtins.head seconds);
          longest = pkgs.lib.foldl' pkgs.lib.max 0;
          slowTimeoutLimitSeconds =
            where: timeout:
            let
              file = ".config/nextest.toml: ${where}";
            in
            assert pkgs.lib.assertMsg (builtins.isAttrs timeout)
              "${file}: slow-timeout is unset or a bare period, which ends no test";
            assert pkgs.lib.assertMsg (
              timeout ? terminate-after
            ) "${file}: slow-timeout has no terminate-after, so it ends no test";
            assert pkgs.lib.assertMsg (
              (timeout.on-timeout or "fail") == "fail"
            ) "${file}: slow-timeout's on-timeout, ${timeout.on-timeout}, passes a hung test";
            wholeSeconds file "slow-timeout's period" timeout.period * timeout.terminate-after
            + wholeSeconds file "slow-timeout's grace-period" (timeout.grace-period or "10s");
          retriedSeconds =
            where: limit: retries:
            let
              file = ".config/nextest.toml: ${where}";
              policy = if builtins.isInt retries then { count = retries; } else retries;
              backoff = policy.backoff or "fixed";
              seconds = name: wholeSeconds file "retries' ${name}";
              delay = seconds "delay" (policy.delay or "0s");
              maxDelay = pkgs.lib.mapNullable (seconds "max-delay") (policy.max-delay or null);
              capped = next: if maxDelay == null then next else pkgs.lib.min next maxDelay;
              exponential =
                builtins.foldl'
                  (delays: _: {
                    next = capped (delays.next * 2);
                    sum = delays.sum + delays.next;
                  })
                  {
                    next = capped delay;
                    sum = 0;
                  }
                  (builtins.genList (_: null) policy.count);
              delaysSeconds = if backoff == "fixed" then policy.count * delay else exponential.sum;
            in
            assert pkgs.lib.assertMsg (builtins.elem backoff [
              "fixed"
              "exponential"
            ]) "${file}: retries' backoff, ${backoff}, is neither fixed nor exponential";
            (policy.count + 1) * limit + delaysSeconds;
          nextestLimitSeconds =
            let
              overrides = nextestDefault.overrides or [ ];
              nameOf = override: "the override for ${override.filter or "a platform"}";
              overridesWith = name: builtins.filter (override: override ? ${name}) overrides;
              limitOf = override: slowTimeoutLimitSeconds (nameOf override) override.slow-timeout;
              profileTimeout = nextestDefault.slow-timeout or null;
              limit = longest (
                [ (slowTimeoutLimitSeconds "profile.default" profileTimeout) ]
                ++ map limitOf (overridesWith "slow-timeout")
              );
              retried = override: retriedSeconds (nameOf override) limit override.retries;
            in
            longest (
              [ (retriedSeconds "profile.default" limit (nextestDefault.retries or 0)) ]
              ++ map retried (overridesWith "retries")
            );
          mutantsRunDefaultProfile = pkgs.lib.assertMsg (builtins.elem "--profile=default" (
            mutantsConfig.additional_cargo_test_args or [ ]
          )) ".cargo/mutants.toml: additional_cargo_test_args doesn't pin --profile=default";
          mutantsPassNoNextestConfig =
            let
              cargoArgs = mutantsConfig.additional_cargo_args or [ ];
              testArgs = mutantsConfig.additional_cargo_test_args or [ ];
              passed = cargoArgs ++ testArgs;
              options = "--(retries|config-file|tool-config-file)(=.*)?";
              found = builtins.filter (arg: builtins.match options arg != null) passed;
            in
            pkgs.lib.assertMsg (
              found == [ ]
            ) ".cargo/mutants.toml: ${builtins.head found} changes the config the check reads";
          testStartSecondsMax = 60;
          mutantTimeoutOutlastsNextest =
            pkgs.lib.assertMsg (mutantTimeoutSeconds > testStartSecondsMax + nextestLimitSeconds)
              (
                ".cargo/mutants.toml: minimum_test_timeout, ${toString mutantTimeoutSeconds}s, "
                + "is not above the ${toString testStartSecondsMax}s a test may wait to start "
                + "and the ${toString nextestLimitSeconds}s that .config/nextest.toml gives it"
              );

          lineWidth = import ./nix/line-width.nix { inherit pkgs width; };

          lineWidthCheck = {
            tools = [
              lineWidth
              pkgs.findutils
            ];
            src = sources.lineWidth;
            text = ''
              ${failsWithout "*"}
              find . -type f -print0 | xargs --null line-width
            '';
          };

          devLint =
            let
              record = import ./nix/dev/commands/lint.nix { inherit pkgs; };
            in
            {
              inherit (record) tools;
              src = sources.devLint;
              text = ''
                cp --recursive . "$HOME/repository"
                chmod --recursive u+w "$HOME/repository"
                cd "$HOME/repository"
                git init --quiet
                git add --force .
                set -- --without-base
                ${record.text}
              '';
            };

          shellProgram =
            program:
            let
              text = builtins.unsafeDiscardStringContext program.text;
            in
            {
              tools = [
                pkgs.bash
                pkgs.shellcheck
              ];
              text = ''
                program=${pkgs.writeText program.name text}
                bash -n -O extglob "$program"
                shellcheck "$program"
              '';
            };

          vulnixWhitelist =
            let
              inherit (pkgs) lib;
              entries = builtins.fromTOML (builtins.readFile ./vulnix.toml);
              listOf =
                matches: values:
                builtins.isList values
                && values != [ ]
                && lib.all (value: builtins.isString value && matches value) values;
              right =
                entry:
                builtins.isAttrs entry
                &&
                  builtins.attrNames entry == [
                    "comment"
                    "cve"
                    "until"
                  ]
                && listOf (cve: builtins.match "CVE-[0-9]{4}-[0-9]{4,}" cve != null) entry.cve
                && listOf (line: builtins.match "[[:space:]]*" line == null) entry.comment
                && builtins.isString entry.until
                && builtins.match "[0-9]{4}-[0-9]{2}-[0-9]{2}" entry.until != null;
              wrong = lib.filterAttrs (_: entry: !right entry) entries;
            in
            {
              tools = [ pkgs.coreutils ];
              text =
                if wrong != { } then
                  ''
                    echo "vulnix.toml: these need CVE ids in cve, a YYYY-MM-DD in until and" \
                      "lines in comment, and nothing else:" \
                      ${lib.escapeShellArg (toString (builtins.attrNames wrong))} >&2
                    exit 1
                  ''
                else
                  ''
                    latest="$(date --utc --date 'today + 6 months' +%F)"
                    ${lib.toShellVar "untils" (lib.mapAttrs (_: entry: entry.until) entries)}
                    for name in "''${!untils[@]}"; do
                      until="''${untils[$name]}"
                      if [ "$(date --utc --date "$until" +%F 2>/dev/null)" != "$until" ]; then
                        echo "vulnix.toml: $name's until, $until, is no day of the calendar" >&2
                        exit 1
                      fi
                      if [[ "$until" > "$latest" ]]; then
                        echo "vulnix.toml: $name's until, $until, is past $latest," \
                          "6 months from today" >&2
                        exit 1
                      fi
                    done
                  '';
            };

          selectExpressionsAreOneValue = {
            tools = [
              pkgs.findutils
              pkgs.gnugrep
            ];
            src = sources.selectExpressionsAreOneValue;
            text = ''
              ${failsWithout "*.rs"}
              status=0
              found="$(grep --recursive --files-with-matches --null-data --perl-regexp \
                'select_expression\s*=\s*\(' .)" || status=$?
              case "$status" in
                0)
                  printf '%s\n' "$found" >&2
                  echo "a select_expression is one value: give each column a field of its own" >&2
                  exit 1
                  ;;
                1) ;;
                *) exit "$status" ;;
              esac
            '';
          };

          attestedLastRelease =
            let
              parsed = builtins.fromTOML (builtins.readFile ./.config/migrations-last-release.toml);
              names = parsed.migrations or null;
            in
            assert pkgs.lib.assertMsg (
              builtins.attrNames parsed == [ "migrations" ]
              && builtins.isList names
              && pkgs.lib.all (name: builtins.isString name && name != "") names
            ) ".config/migrations-last-release.toml: expected migrations = [ \"...\" ]";
            names;

          migrations =
            pkgs.runCommand "garimpo-migrations"
              {
                nativeBuildInputs = [
                  (postgres.cluster {
                    directory = ''"$NIX_BUILD_TOP/postgres"'';
                    reach = postgres.socket;
                    settings = {
                      fsync = "off";
                      synchronous_commit = "off";
                      full_page_writes = "off";
                    };
                  })
                  pkgs.diesel-cli
                  pkgs.gawk
                  postgres.postgresql
                ];
                src = sources.migrations;

                __darwinAllowLocalNetworking = true;
              }
              ''
                cd "$src"

                trap 'postgres-cluster stop' EXIT
                postgres-cluster start
                DATABASE_URL="$(postgres-cluster url)"
                export DATABASE_URL PGREQUIREAUTH=none

                dump() {
                  pg_dump --schema-only --restrict-key=check \
                    --exclude-table=__diesel_schema_migrations "$DATABASE_URL"
                }

                catalog() {
                  psql "$DATABASE_URL" --no-psqlrc --quiet --tuples-only --no-align \
                    --field-separator=$'\t' --set=ON_ERROR_STOP=1 <<'SQL'
                  CREATE FUNCTION pg_temp.domain_rejects_null(type_oid oid) RETURNS boolean
                    LANGUAGE plpgsql AS $$
                  DECLARE
                    schema_name name;
                    type_name name;
                    base oid;
                  BEGIN
                    SELECT n.nspname, t.typname, t.typbasetype
                      INTO schema_name, type_name, base
                      FROM pg_type t
                      JOIN pg_namespace n ON n.oid = t.typnamespace
                     WHERE t.oid = type_oid;
                    IF base IS NULL OR base = 0 THEN
                      RETURN FALSE;
                    END IF;
                    EXECUTE format('SELECT NULL::%I.%I', schema_name, type_name);
                    RETURN FALSE;
                  EXCEPTION
                    WHEN not_null_violation OR check_violation THEN
                      RETURN TRUE;
                  END
                  $$;
                  SELECT 'rel', c.oid, n.nspname, c.relname, c.relkind
                    FROM pg_class c
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                   WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f', 'c')
                     AND c.relname <> '__diesel_schema_migrations'
                     AND n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                  SELECT 'att', a.attrelid, a.attnum, n.nspname, c.relname, c.relkind,
                         a.attname, a.atttypid, a.atttypmod, a.attcollation, a.attnotnull,
                         a.attidentity, a.attgenerated, pg_temp.domain_rejects_null(a.atttypid)
                    FROM pg_attribute a
                    JOIN pg_class c ON c.oid = a.attrelid
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                   WHERE a.attnum > 0
                     AND NOT a.attisdropped
                     AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'c')
                     AND c.relname <> '__diesel_schema_migrations'
                     AND n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                  SELECT 'typ', t.oid, n.nspname, t.typname, t.typtype, t.typnotnull
                    FROM pg_type t
                    JOIN pg_namespace n ON n.oid = t.typnamespace
                   WHERE t.typtype IN ('c', 'd', 'e', 'r', 'm')
                     AND (t.typrelid = 0 OR EXISTS (
                       SELECT 1 FROM pg_class c WHERE c.oid = t.typrelid AND c.relkind = 'c'
                     ))
                     AND n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                  SELECT 'enm', e.oid, e.enumtypid, n.nspname, t.typname, e.enumlabel
                    FROM pg_enum e
                    JOIN pg_type t ON t.oid = e.enumtypid
                    JOIN pg_namespace n ON n.oid = t.typnamespace
                   WHERE n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                  SELECT 'prc', p.oid, n.nspname, p.proname,
                         pg_get_function_identity_arguments(p.oid), p.prorettype,
                         CASE WHEN p.prokind IN ('f', 'p', 'w')
                           THEN md5(pg_get_functiondef(p.oid))
                           ELSE '''
                         END
                    FROM pg_proc p
                    JOIN pg_namespace n ON n.oid = p.pronamespace
                   WHERE n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                  SELECT 'trg', t.oid, t.tgrelid, n.nspname, c.relname, t.tgname,
                         t.tgenabled, md5(pg_get_triggerdef(t.oid))
                    FROM pg_trigger t
                    JOIN pg_class c ON c.oid = t.tgrelid
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                   WHERE NOT t.tgisinternal
                     AND n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                  SELECT 'idx', i.indexrelid, i.indrelid, n.nspname, c.relname, ic.relname,
                         i.indisunique
                    FROM pg_index i
                    JOIN pg_class c ON c.oid = i.indrelid
                    JOIN pg_class ic ON ic.oid = i.indexrelid
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                   WHERE c.relname <> '__diesel_schema_migrations'
                     AND n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                  SELECT 'con', con.oid,
                         CASE WHEN con.conrelid <> 0 THEN 'rel' ELSE 'typ' END,
                         CASE WHEN con.conrelid <> 0 THEN con.conrelid ELSE con.contypid END,
                         n.nspname,
                         CASE WHEN con.conrelid <> 0 THEN c.relname ELSE t.typname END,
                         con.conname, con.contype
                    FROM pg_constraint con
                    JOIN pg_namespace n ON n.oid = con.connamespace
                    LEFT JOIN pg_class c ON c.oid = con.conrelid
                    LEFT JOIN pg_type t ON t.oid = con.contypid
                   WHERE con.contype IN ('c', 'f', 'p', 'u', 'x', 'n')
                     AND (c.relname IS NULL OR c.relname <> '__diesel_schema_migrations')
                     AND n.nspname !~ '^pg_'
                     AND n.nspname <> 'information_schema';
                SQL
                }

                declare -A attested=()
                ${pkgs.lib.concatMapStringsSep "\n                " (
                  name: "attested[${pkgs.lib.escapeShellArg name}]=1"
                ) attestedLastRelease}

                shopt -s nullglob

                one_at_a_time="$NIX_BUILD_TOP/one-at-a-time"
                mkdir "$one_at_a_time"
                names=()
                declare -A seen=()
                for migration in migrations/*; do
                  name="$(basename "$migration")"
                  names+=("$name")
                  seen["$name"]=1
                  dump > "$NIX_BUILD_TOP/before-$name"
                  catalog > "$NIX_BUILD_TOP/catalog-before-$name"
                  ln -s "$src/$migration" "$one_at_a_time/"
                  diesel migration run --migration-dir "$one_at_a_time"
                  catalog > "$NIX_BUILD_TOP/catalog-after-$name"
                  is_attested=0
                  if [ -n "''${attested["$name"]:-}" ]; then
                    is_attested=1
                  fi
                  gawk --assign migration="$name" --assign attested="$is_attested" \
                    --file ${./nix/migrations-catalog.awk} \
                    "$NIX_BUILD_TOP/catalog-before-$name" "$NIX_BUILD_TOP/catalog-after-$name"
                done

                for name in "''${!attested[@]}"; do
                  if [ -z "''${seen["$name"]:-}" ]; then
                    echo "$name in .config/migrations-last-release.toml names no migration" >&2
                    exit 1
                  fi
                done

                for ((index = ''${#names[@]} - 1; index >= 0; index--)); do
                  name="''${names[index]}"
                  diesel migration revert --number=1 --migration-dir "$one_at_a_time"
                  dump > "$NIX_BUILD_TOP/reverted"
                  if ! diff -u "$NIX_BUILD_TOP/before-$name" "$NIX_BUILD_TOP/reverted"; then
                    echo "the down.sql of $name left behind what the diff above shows" >&2
                    exit 1
                  fi
                done

                diesel migration run

                if ! postgres-cluster start; then
                  echo "a migration changed a setting that postgres-cluster start reads back" >&2
                  exit 1
                fi

                defaults="$(psql "$DATABASE_URL" --no-psqlrc --tuples-only --no-align --command "
                  SELECT format('the column %s.%I', c.oid::regclass, a.attname)
                    FROM pg_attrdef d
                    JOIN pg_attribute a ON (a.attrelid, a.attnum) = (d.adrelid, d.adnum)
                    JOIN pg_class c ON c.oid = d.adrelid
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                   WHERE a.attgenerated = '''
                     AND c.relname <> '__diesel_schema_migrations'
                     AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                  UNION ALL
                  SELECT format('the column %s.%I, GENERATED BY DEFAULT',
                                c.oid::regclass, a.attname)
                    FROM pg_attribute a
                    JOIN pg_class c ON c.oid = a.attrelid
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                   WHERE a.attidentity = 'd'
                     AND NOT a.attisdropped
                     AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                  UNION ALL
                  SELECT format('the domain %s', t.oid::regtype)
                    FROM pg_type t
                    JOIN pg_namespace n ON n.oid = t.typnamespace
                   WHERE t.typtype = 'd'
                     AND t.typdefault IS NOT NULL
                     AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                   ORDER BY 1")"
                if [ -n "$defaults" ]; then
                  echo "$defaults" >&2
                  echo "each has a default, and the migrations give none:" \
                    "the code writes each value" >&2
                  exit 1
                fi

                first_normal_object_id=16384
                commented="$(psql "$DATABASE_URL" --no-psqlrc --tuples-only --no-align --command "
                  SELECT pg_describe_object(d.classoid, d.objoid, d.objsubid)
                    FROM pg_description d
                   WHERE d.objoid >= $first_normal_object_id
                  UNION ALL
                  SELECT pg_describe_object(s.classoid, s.objoid, 0)
                    FROM pg_shdescription s
                   WHERE s.objoid >= $first_normal_object_id
                   ORDER BY 1")"
                if [ -n "$commented" ]; then
                  echo "$commented" >&2
                  echo "each has a COMMENT ON: say it in a name, a type or a check" >&2
                  exit 1
                fi

                diesel print-schema > "$NIX_BUILD_TOP/schema.rs"
                if ! diff -u database/schema/src/schema.rs "$NIX_BUILD_TOP/schema.rs"; then
                  echo "database/schema/src/schema.rs isn't what the migrations make:" \
                    "run dev schema" >&2
                  exit 1
                fi

                touch "$out"
              '';

          webDepsHash = "sha256-JjlANCiUqy4NAE+VaWWquMN0yIAx1MXbHEKMiI8DoxE=";

          webDepsSrc = pkgs.lib.fileset.toSource {
            root = ./frontend;
            fileset = pkgs.lib.fileset.unions [
              ./frontend/package.json
              ./frontend/package-lock.json
            ];
          };

          webDeps = pkgs.fetchNpmDeps {
            name = "garimpo-web-npm-deps";
            src = webDepsSrc;
            hash = webDepsHash;
          };

          webPrettierRunner = pkgs.writeText "run-prettier.mjs" ''
            import { spawnSync } from "node:child_process";
            import fs from "node:fs";
            import os from "node:os";
            import path from "node:path";
            import { fileURLToPath } from "node:url";

            const config = JSON.parse(fs.readFileSync(".prettierrc", "utf8"));
            if (Array.isArray(config.plugins)) {
              config.plugins = config.plugins.map((plugin) => {
                const isRelativeOrAbsolute =
                  typeof plugin !== "string"
                  || plugin.startsWith(".")
                  || plugin.startsWith("/")
                  || plugin.startsWith("file:");
                if (isRelativeOrAbsolute) {
                  return plugin;
                }
                return fileURLToPath(import.meta.resolve(plugin));
              });
            }

            const prettierBin = fileURLToPath(
              new URL("./node_modules/prettier/bin/prettier.cjs", import.meta.url),
            );
            let result;
            const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "garimpo-prettier-"));
            try {
              const configPath = path.join(tempDir, ".prettierrc.json");
              fs.writeFileSync(configPath, JSON.stringify(config));
              result = spawnSync(
                process.execPath,
                [
                  prettierBin,
                  "--config",
                  configPath,
                  "--ignore-path",
                  ".prettierignore",
                  ...process.argv.slice(2),
                ],
                { stdio: "inherit" },
              );
            } finally {
              fs.rmSync(tempDir, { recursive: true, force: true });
            }
            if (result.error) {
              throw result.error;
            }
            if (result.signal) {
              process.kill(process.pid, result.signal);
            }
            process.exitCode = result.status ?? 1;
          '';

          webPrettierDeps = pkgs.buildNpmPackage {
            pname = "garimpo-web-prettier-deps";
            inherit version;
            src = webDepsSrc;
            nodejs = pkgs.nodejs_24;
            npmDeps = webDeps;
            dontNpmBuild = true;
            installPhase = ''
              runHook preInstall
              mkdir -p "$out/lib"
              cp -r node_modules "$out/lib/node_modules"
              cp ${webPrettierRunner} "$out/lib/run-prettier.mjs"
              runHook postInstall
            '';
          };

          webPrettier = pkgs.writeShellApplication {
            name = "garimpo-prettier";
            inheritPath = false;
            text = ''
              exec ${pkgs.lib.getExe pkgs.nodejs_24} ${webPrettierDeps}/lib/run-prettier.mjs "$@"
            '';
          };

          web = pkgs.buildNpmPackage {
            pname = "garimpo-web";
            inherit version;
            src = sources.web;
            sourceRoot = "source/frontend";
            nodejs = pkgs.nodejs_24;
            npmDeps = webDeps;
            dontPatchShebangs = true;
            nativeBuildInputs = [ pkgs.protobuf ];
            installPhase = ''
              runHook preInstall
              npm prune --omit=dev
              rm -rf node_modules/.bin node_modules/@grpc/proto-loader/build/bin
              mkdir -p "$out"
              cp -r build node_modules package.json "$out/"
              runHook postInstall
            '';
            meta = {
              description = "Web control plane for garimpo";
              homepage = "https://github.com/lorenzolfm/garimpo";
              license = pkgs.lib.licenses.asl20;
              platforms = systems;
            };
          };

          webCheck = pkgs.buildNpmPackage {
            pname = "garimpo-web-check";
            inherit version;
            src = sources.webCheck;
            sourceRoot = "source/frontend";
            nodejs = pkgs.nodejs_24;
            npmDeps = webDeps;
            nativeBuildInputs = [ pkgs.protobuf ];
            buildPhase = ''
              runHook preBuild
              npm run check
              npm run format:check
              npm test
              runHook postBuild
            '';
            installPhase = ''
              touch "$out"
            '';
          };

          webRuntime = pkgs.nodejs-slim_24;

          nodeLibraryPrograms =
            map (program: "${pkgs.c-ares}/bin/${program}") [
              "adig"
              "ahost"
            ]
            ++ map (program: "${pkgs.hdrhistogram_c}/bin/${program}") [
              "hdr_atomic_test"
              "hdr_decoder"
              "hdr_histogram_atomic_concurrency_test"
              "hdr_histogram_atomic_test"
              "hdr_histogram_log_test"
              "hdr_histogram_perf"
              "hdr_histogram_test"
              "hiccup"
            ]
            ++ map (program: "${pkgs.simdutf}/bin/${program}") [
              "fastbase64"
              "fastbase64.coreutils"
              "sutf"
            ]
            ++ [ "${pkgs.zstd.out}/bin/pzstd" ];

          services = [
            ciServer
            ciWorker
            ciAnalyst
            checked.analystImage.claude
            web
            webRuntime
            pkgs.cacert
          ];
          serviceClosures = pkgs.writeText "garimpo-service-closures" (
            pkgs.lib.concatMapStrings (path: "${path}\n") services
          );

          testPostgresCheck = import ./nix/test-postgres-check.nix {
            inherit
              pkgs
              postgres
              sandboxTestPostgres
              onTestPostgres
              testPostgres
              ;
          };

          moduleChecks = import ./nix/modules/checks.nix {
            inherit self nixpkgs pkgs;
            runnerEntrypoint = runnerEntrypointBundle.package;
          };

          sharedCiChecks =
            let
              prefixed = pkgs.lib.mapAttrs' (
                name: drv: pkgs.lib.nameValuePair "shared-ci-${name}" drv
              ) sharedCi.checks.${system};
            in
            assert pkgs.lib.assertMsg (
              prefixed != { }
            ) "prototypes/shared-ci/flake.nix: checks.${system} is empty";
            prefixed;

          runnerEntrypointBundle = import ./nix/runner-entrypoint.nix {
            inherit pkgs systems;
          };

          dev = import ./nix/dev {
            inherit
              pkgs
              toolchain
              buildTools
              clippyRun
              clippyFuzzRun
              clippyGated
              clippyIsolatedWorkersMax
              isolatedCrates
              testRun
              doctestLimit
              onTestPostgres
              postgres
              testPostgres
              lineWidth
              webPrettier
              ;
            testTools = common.nativeCheckInputs;
          };

          preCommitHook = pkgs.writeShellApplication {
            name = "pre-commit";
            inheritPath = false;
            text = ''
              dev_bin=${pkgs.lib.escapeShellArg (pkgs.lib.getExe dev)}
              case "''${GARIMPO_DEV:-}" in
                ${builtins.storeDir}/*-dev/bin/dev)
                  if [ -x "$GARIMPO_DEV" ]; then
                    dev_bin="$GARIMPO_DEV"
                  fi
                  ;;
              esac
              "$dev_bin" fmt --check
              "$dev_bin" lint
            '';
          };

          installGitHooks = pkgs.writeShellApplication {
            name = "garimpo-install-git-hooks";
            inheritPath = false;
            runtimeInputs = [
              pkgs.git
              pkgs.gnugrep
            ];
            text = ''
              root="$(git rev-parse --show-toplevel 2>/dev/null)" || exit 0
              if ! grep --quiet --line-regexp 'name = "garimpo"' \
                "$root/Cargo.toml" 2>/dev/null; then
                exit 0
              fi

              git_dir="$(git rev-parse --path-format=absolute --git-dir)"
              git_common_dir="$(git rev-parse --path-format=absolute --git-common-dir)"
              scope=(--local)
              if [ "$git_dir" != "$git_common_dir" ]; then
                format_version="$(
                  git config --local --get core.repositoryformatversion 2>/dev/null || echo 0
                )"
                case "$format_version" in
                  "" | *[!0-9]*) format_version=0 ;;
                esac
                worktree_config="$(
                  git config --local --bool --get extensions.worktreeConfig 2>/dev/null ||
                    echo false
                )"
                if [ "$format_version" -ge 1 ] && [ "$worktree_config" = "true" ]; then
                  scope=(--worktree)
                fi
              fi

              target=${pkgs.lib.escapeShellArg "${preCommitHook}/bin"}
              current="$(git config "''${scope[@]}" --get core.hooksPath 2>/dev/null || true)"
              if [ "$current" = "$target" ]; then
                exit 0
              fi

              if [ -z "$current" ] && [ "''${scope[0]}" = "--worktree" ]; then
                local_hooks="$(git config --local --get core.hooksPath 2>/dev/null || true)"
                case "$local_hooks" in
                  "" | ${builtins.storeDir}/*-pre-commit/bin) ;;
                  *)
                    echo "garimpo: keeping custom core.hooksPath '$local_hooks'" \
                      "(expected $target)" >&2
                    exit 0
                    ;;
                esac
              fi

              case "$current" in
                "" | ${builtins.storeDir}/*-pre-commit/bin)
                  if ! git config "''${scope[@]}" core.hooksPath "$target"; then
                    echo "garimpo: could not set git core.hooksPath;" \
                      "pre-commit hook not installed" >&2
                  fi
                  ;;
                *)
                  echo "garimpo: keeping custom core.hooksPath '$current' (expected $target)" >&2
                  ;;
              esac
            '';
          };

          shippedAt =
            revision:
            let
              uncheckedImage = pkgs.dockerTools.buildLayeredImage {
                name = common.pname;
                tag = "local";
                contents = [ pkgs.cacert ];
                config = {
                  Entrypoint = [ binary ];
                  Env = [
                    "SERVICE_VERSION=${revision}"
                    "GARIMPO_COMMIT=${if revision == "dirty" then "none" else revision}"
                    "RUST_LOG=info"
                    "DRAIN_SECONDS=4"
                    "MIGRATE_WAIT_SECONDS=60"
                    "ADMIN_HASHER_SLOTS=2"
                    "ADMIN_ERROR_FLOOR_MILLIS=1000"
                    "TRUSTED_PROXIES=none"
                    "SSL_CERT_FILE=${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt"
                  ];
                  User = "65532:65532";
                  Labels = {
                    "org.opencontainers.image.revision" = revision;
                    "org.opencontainers.image.source" = ciServer.meta.homepage;
                  };
                };
              };

              checkedImage = checkImage "garimpo-checked-image.tar.gz" uncheckedImage [ binary ];

              serverImage =
                pkgs.runCommand "garimpo-image.tar.gz"
                  {
                    nativeBuildInputs = [
                      pkgs.gnutar
                      pkgs.gzip
                      pkgs.jq
                    ];
                  }
                  ''
                    tar --extract --gzip --file ${checkedImage} manifest.json
                    config="$(jq --raw-output '.[0].Config' manifest.json)"
                    tar --extract --gzip --file ${checkedImage} "$config"
                    named='.config.Labels["org.opencontainers.image.revision"] as $revision'
                    named+=' | (if $revision == "dirty" then "none" else $revision end) as $commit'
                    named+=' | [.config.Env[] | select(startswith("GARIMPO_COMMIT="))]'
                    named+=' == ["GARIMPO_COMMIT=" + $commit]'
                    if ! jq --exit-status "$named" "$config" >/dev/null; then
                      jq '.config | {Env, Labels}' "$config" >&2
                      echo "the image's GARIMPO_COMMIT is not its revision, or none for a dirty" \
                        "tree: the server would not start, or would log requests under another" \
                        "commit" >&2
                      exit 1
                    fi
                    ln --symbolic ${checkedImage} "$out"
                  '';

              uncheckedWebImage = pkgs.dockerTools.buildLayeredImage {
                name = "garimpo-web";
                tag = "local";
                config = {
                  Entrypoint = [
                    "${webRuntime}/bin/node"
                    "${web}/build/index.js"
                  ];
                  WorkingDir = "${web}";
                  Env = [
                    "NODE_ENV=production"
                    "HOST=0.0.0.0"
                    "PORT=3000"
                  ];
                  User = "65532:65532";
                  Labels = {
                    "org.opencontainers.image.revision" = revision;
                    "org.opencontainers.image.source" = web.meta.homepage;
                  };
                };
              };

              webImage = checkImage "garimpo-web-image.tar.gz" uncheckedWebImage (
                [ "${webRuntime}/bin/node" ] ++ nodeLibraryPrograms
              );

              workerImage = import ./nix/worker-image.nix {
                inherit
                  pkgs
                  crane
                  toolchain
                  version
                  revision
                  workerBuild
                  ;
                src = sources.workspace;
                onlyWorker = onlyCratesOf "garimpo-worker" sources.worker;
                inherit (ciWorker.meta) homepage;
                inherit (ciWorker) meta;
              };

              analystImage = import ./nix/analyst-image.nix {
                inherit pkgs checkImage revision;
                analyst = ciAnalyst;
              };

              analystApiImage = import ./nix/analyst-image.nix {
                inherit pkgs checkImage revision;
                analyst = ciAnalyst;
                harness = "api";
              };

              fuzzImage = import ./nix/fuzz-image.nix {
                inherit
                  pkgs
                  craneLib
                  version
                  revision
                  ;
                src = sources.workspace;
                onlyFuzz = onlyCratesOf "fuzz" sources.fuzzImage;
                garimpoToml = ./garimpo.toml;
                inherit (ciServer.meta) homepage;
                runnerEntrypoint = runnerEntrypointBundle.package;
              };

              mutantsImage = import ./nix/mutants-image.nix {
                inherit
                  pkgs
                  craneLib
                  toolchain
                  revision
                  ;
                src = sources.mutants;
                garimpoToml = ./garimpo.toml;
                inherit (ciServer.meta) homepage;
                runnerEntrypoint = runnerEntrypointBundle.package;
              };

              images = {
                garimpo = serverImage;
                garimpo-analyst = analystImage.image;
                garimpo-web = webImage;
                garimpo-worker = workerImage.image;
              };
              batchImages = {
                garimpo-fuzz = fuzzImage.image;
                garimpo-mutants = mutantsImage.image;
              };

              deployBundle = import ./nix/deploy.nix {
                inherit
                  pkgs
                  revision
                  ci
                  images
                  batchImages
                  ;
                root = ./.;
                publicPackages = {
                  garimpo = ciServer;
                  garimpo-web = web;
                  garimpo-worker = ciWorker;
                };
                batchChecks = [
                  fuzzImage.check
                  mutantsImage.check
                ];
              };

              packages = {
                inherit dev serviceClosures web;
                garimpo = ciServer;
                garimpo-worker = ciWorker;
                garimpo-analyst = ciAnalyst;
                default = ciServer;
                runnerEntrypoint = runnerEntrypointBundle.package;
              }
              // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
                image = serverImage;
                inherit webImage;
                workerImage = workerImage.image;
                analystImage = analystImage.image;
                analystApiImage = analystApiImage.image;
                fuzzImage = fuzzImage.image;
                mutantsImage = mutantsImage.image;
              }
              // pkgs.lib.optionalAttrs deploys {
                inherit (deployBundle) deploy publishBatchImages;
              };
            in
            {
              inherit
                analystApiImage
                analystImage
                batchImages
                deployBundle
                fuzzImage
                images
                mutantsImage
                packages
                workerImage
                ;
            };
          released = shippedAt (self.rev or "dirty");
          checked = shippedAt "0123456789abcdef0123456789abcdef01234567";

          serverBuilds = {
            inherit (moduleChecks) quickstart quickstartFlags;
            inherit serviceClosures;
            workerImage = checked.workerImage.check;
            analystImage = checked.analystImage.check;
            analystApiImage = checked.analystApiImage.image;
            analystApiImageCheck = checked.analystApiImage.check;
          }
          // pkgs.lib.optionalAttrs deploys { inherit (checked.deployBundle) deploy; };

          server = pkgs.linkFarm "garimpo-server" serverBuilds // serverBuilds;

          lint = import ./nix/lint.nix {
            inherit pkgs;
            checks = {
              inherit
                actionlint
                devLint
                fmtNix
                fmtProto
                fmtRust
                selectExpressionsAreOneValue
                shellcheck
                vulnixWhitelist
                weeklyScript
                ;
              formatter = shellProgram formatter;
              installGitHooks = shellProgram installGitHooks;
              lineWidth = lineWidthCheck;
              preCommitHook = shellProgram preCommitHook;
            }
            // pkgs.lib.optionalAttrs deploys { deployScript = checked.deployBundle.check; };
          };

          rustBuilds = {
            garimpo = ciServer;
            garimpo-analyst = ciAnalyst;
            garimpo-worker = ciWorker;
          }
          // clippyChecks
          // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            garimpo-fuzz = checked.fuzzImage.fuzzBuilt;
            garimpo-mutants-workspace = checked.mutantsImage.workspace;
            garimpo-worker-static = checked.workerImage.staticWorker;
          };

          jobs =
            checks
            // pkgs.lib.genAttrs ci.nix.extra_outputs (
              output: checked.packages.${pkgs.lib.removePrefix "packages.{system}." output}
            );
          partsOf = job: pkgs.lib.mapAttrs' (name: pkgs.lib.nameValuePair "${job}.${name}");
          jobsInParts =
            removeAttrs jobs [
              "lint"
              "server"
            ]
            // partsOf "lint" lint.passthru
            // pkgs.lib.optionalAttrs (jobs ? server) (partsOf "server" serverBuilds);

          jobsIgnoreCommit = import ./nix/jobs-ignore-commit.nix {
            inherit
              pkgs
              system
              inputs
              files
              rustBuilds
              ;
            jobs = jobsInParts;
            root = ./.;
          };

          checkedProgram =
            {
              package,
              src,
              args,
              env ? { },
            }:
            assert pkgs.lib.assertMsg (
              builtins.isString package && package != ""
            ) "checkedProgram: package must be a non-empty string";
            assert pkgs.lib.assertMsg (
              builtins.isString args && args != ""
            ) "checkedProgram: args must be a non-empty string";
            assert pkgs.lib.assertMsg (
              builtins.isAttrs env && !(env ? src) && !(env ? postPatch)
            ) "checkedProgram: env must be an attribute set without src or postPatch";
            craneLib.mkCargoDerivation (
              common
              // onlyCratesOf package src
              // env
              // {
                pname = "${package}-check";
                cargoArtifacts = checkedDeps;
                buildPhaseCargoCommand = cargoCheck args;
                doCheck = false;
                doInstallCargoArtifacts = false;
              }
            );

          filters = import ./nix/filters.nix {
            inherit pkgs files;
            jobs = checks // lint.passthru;
            programs = {
              inherit web;
              server = ciServer;
            };
            checkedPrograms = {
              analyst = checkedProgram {
                package = "garimpo-analyst";
                src = sources.analyst;
                args = ciAnalystArgs;
              };
              worker = checkedProgram {
                package = "garimpo-worker";
                src = sources.worker;
                args = ciWorkerArgs;
                env = {
                  GARIMPO_WORKER_BUILD = workerBuild;
                };
              };
            };
            fuzzTested = testedOn "--package fuzz";
          };

          oneJobPerBuild = import ./nix/one-job-per-build.nix {
            inherit pkgs sources jobs;
            shared = [ ciWorker ];
          };

          formatter = pkgs.writeShellApplication {
            name = "garimpo-fmt";
            text = ''
              args=()
              for arg in "$@"; do
                case "$arg" in
                  --check) args=(--check) ;;
                  .) ;;
                  -*)
                    echo "nix fmt: unknown option '$arg'" >&2
                    exit 2
                    ;;
                  *) echo "nix fmt: ignored '$arg', as dev fmt formats the whole tree" >&2 ;;
                esac
              done
              exec ${pkgs.lib.getExe dev} fmt "''${args[@]}"
            '';
          };

          shell = pkgs.mkShell {
            packages = buildTools ++ [
              dev
              pkgs.cargo-nextest
              pkgs.diesel-cli
              pkgs.grpcurl
              pkgs.nodejs_24
              postgres.postgresql
            ];

            GARIMPO_DEV = pkgs.lib.getExe dev;

            shellHook = ''
              ${pkgs.lib.getExe installGitHooks}
              rust="$(rustc --version | cut -d' ' -f2)"
              echo "garimpo: rust $rust; run 'dev help' for the command set" >&2
            '';
          };

          checks = {
            inherit
              lint
              migrations
              sentinelProbes
              testOnlyQueries
              webCheck
              workerDeploy
              ;
            runnerEntrypoint = runnerEntrypointBundle.check;
            test = tested;
            testPostgres = testPostgresCheck;
            devShell = shell.inputDerivation;
          }
          // clippyChecks
          // builtins.removeAttrs moduleChecks (builtins.attrNames serverBuilds)
          // sharedCiChecks
          // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            inherit server;
          };

          deploys = system == "x86_64-linux";
          deployGates = import ./nix/deploy-gates.nix {
            inherit
              ci
              system
              checks
              services
              serverBuilds
              dev
              ;
            inherit (checked) batchImages packages;
            deployImages = checked.images;
            inherit (pkgs) lib;
            project = builtins.fromTOML (builtins.readFile ./garimpo.toml);
          };
        in
        {
          inherit
            filters
            jobsIgnoreCommit
            jobsInParts
            oneJobPerBuild
            rustBuilds
            ;
          packages =
            released.packages
            // pkgs.lib.optionalAttrs deploys {
              deploy =
                assert deployGates.valid;
                released.packages.deploy;
              publishBatchImages =
                assert deployGates.valid;
                released.packages.publishBatchImages;
            };
          checks =
            assert mutantTimeoutOutlastsNextest;
            assert mutantsRunDefaultProfile;
            assert mutantsPassNoNextestConfig;
            assert !deploys || deployGates.configuration;
            checks
            // pkgs.lib.optionalAttrs deploys {
              server = pkgs.lib.extendDerivation deployGates.valid { } checks.server;
            };

          eloMutantsImage = import ./nix/elo-mutants-image.nix {
            inherit pkgs craneLib;
            runnerEntrypoint = runnerEntrypointBundle.package;
          };
          inherit formatter shell;
        };

      bySystem = nixpkgs.lib.genAttrs systems build;
    in
    {
      devShells = nixpkgs.lib.mapAttrs (_: built: { default = built.shell; }) bySystem;

      lib = nixpkgs.lib.genAttrs [
        "eloMutantsImage"
        "filters"
        "jobsIgnoreCommit"
        "jobsInParts"
        "oneJobPerBuild"
        "rustBuilds"
      ] (name: nixpkgs.lib.mapAttrs (_: built: built.${name}) bySystem);

      packages = nixpkgs.lib.mapAttrs (_: built: built.packages) bySystem;

      checks = nixpkgs.lib.mapAttrs (_: built: built.checks) bySystem;

      formatter = nixpkgs.lib.mapAttrs (_: built: built.formatter) bySystem;

      nixosModules = {
        garimpo-worker = import ./nix/modules/nixos-worker.nix { inherit self; };
        default = self.nixosModules.garimpo-worker;
      };

      darwinModules = {
        garimpo-worker = import ./nix/modules/darwin-worker.nix { inherit self; };
        default = self.darwinModules.garimpo-worker;
      };
    };
}
