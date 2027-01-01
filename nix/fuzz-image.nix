{
  pkgs,
  craneLib,
  version,
  src,
  onlyFuzz,
  garimpoToml,
  revision,
  homepage,
  runnerEntrypoint,
}:
let
  inherit (pkgs) lib;

  manifest = builtins.fromTOML (builtins.readFile garimpoToml);
  declaredTargets = lib.sort builtins.lessThan (
    map (target: target.name) (manifest.fuzz_targets or [ ])
  );
  declaredDictTargets = lib.sort builtins.lessThan (
    map (target: target.name) (
      builtins.filter (target: (target.dictionary or null) != null) (manifest.fuzz_targets or [ ])
    )
  );

  fuzzRustflags = lib.concatStringsSep " " [
    "-C passes=sancov-module"
    "-C llvm-args=-sanitizer-coverage-level=4"
    "-C llvm-args=-sanitizer-coverage-inline-8bit-counters"
    "-C llvm-args=-sanitizer-coverage-pc-table"
    "-C llvm-args=-sanitizer-coverage-trace-compares"
    "--cfg fuzzing"
    "-C debug-assertions=on"
    "-C overflow-checks=on"
  ];

  hostTarget = pkgs.stdenv.hostPlatform.rust.rustcTarget;
  hostTargetEnv = lib.toUpper (builtins.replaceStrings [ "-" ] [ "_" ] hostTarget);

  fuzzCommon = {
    pname = "garimpo-fuzz";
    inherit version src;
    strictDeps = true;
    cargoExtraArgs = "--locked --package fuzz --features libfuzzer --bins";
    CARGO_BUILD_TARGET = hostTarget;
    "CARGO_TARGET_${hostTargetEnv}_RUSTFLAGS" = fuzzRustflags;
    nativeBuildInputs = [ pkgs.protobuf ];
    doCheck = false;
  };

  fuzzDeps = craneLib.buildDepsOnly (
    fuzzCommon
    // {
      cargoExtraArgs = "--locked --package fuzz --features libfuzzer --lib";
    }
  );

  fuzzBuilt =
    assert lib.assertMsg (declaredTargets != [ ]) "garimpo.toml: fuzz_targets must not be empty";
    craneLib.mkCargoDerivation (
      fuzzCommon
      // onlyFuzz
      // {
        cargoArtifacts = fuzzDeps;
        doInstallCargoArtifacts = false;
        buildPhaseCargoCommand = ''
          cargo build --release --locked --package fuzz --features libfuzzer --bins
        '';
        installPhaseCommand = ''
          mkdir --parents "$out/targets"
          cp --recursive fuzz/corpus "$out/corpus"
          cp --recursive fuzz/dict "$out/dict"
          shopt -s nullglob
          built_count=0
          for file in fuzz/fuzz_targets/*.rs; do
            name="''${file##*/}"
            name="''${name%.rs}"
            bin="target/${hostTarget}/release/$name"
            if [ ! -x "$bin" ]; then
              echo "garimpo-fuzz: missing built binary $bin" >&2
              exit 1
            fi
            if [ ! -d "$out/corpus/$name" ]; then
              echo "garimpo-fuzz: missing seed corpus $out/corpus/$name" >&2
              exit 1
            fi
            if [ -f "$out/dict/$name.dict" ]; then
              "$bin" -runs=0 "-dict=$out/dict/$name.dict" "$out/corpus/$name"
            else
              "$bin" -runs=0 "$out/corpus/$name"
            fi
            install -m 0755 "$bin" "$out/targets/$name"
            built_count=$((built_count + 1))
          done
          if [ "$built_count" -eq 0 ]; then
            echo "garimpo-fuzz: found no fuzz targets" >&2
            exit 1
          fi
        '';
      }
    );

  keptReferences = [
    pkgs.stdenv.cc.libc.out
    pkgs.stdenv.cc.cc.lib
  ];

  fuzzTargets =
    pkgs.runCommand "garimpo-fuzz-targets"
      {
        nativeBuildInputs = [
          pkgs.coreutils
          pkgs.gnugrep
          pkgs.removeReferencesTo
        ];
        allowedReferences = keptReferences;
      }
      ''
        set -euo pipefail
        cp --recursive --no-preserve=mode ${fuzzBuilt} "$out"
        chmod +x "$out"/targets/*
        refs_file="$(mktemp)"
        trap 'rm --force "$refs_file"' EXIT
        grep_status=0
        grep --binary-files=text --only-matching --no-filename --extended-regexp \
          "$NIX_STORE/[0-9a-z]{32}-[0-9A-Za-z+._?=-]+" "$out"/targets/* \
          > "$refs_file" || grep_status=$?
        case "$grep_status" in
          0 | 1) ;;
          *) exit "$grep_status" ;;
        esac
        while IFS= read -r path; do
          [ -n "$path" ] || continue
          case " ${toString keptReferences} " in
            *" $path "*) ;;
            *) remove-references-to -t "$path" "$out"/targets/* ;;
          esac
        done < <(LC_ALL=C sort --unique "$refs_file")
        shopt -s nullglob
        verified_count=0
        for target in "$out"/targets/*; do
          name="''${target##*/}"
          if [ -f "$out/dict/$name.dict" ]; then
            "$target" -runs=0 "-dict=$out/dict/$name.dict" "$out/corpus/$name"
          else
            "$target" -runs=0 "$out/corpus/$name"
          fi
          "$target" -help=1 >/dev/null 2>&1
          verified_count=$((verified_count + 1))
        done
        if [ "$verified_count" -eq 0 ]; then
          echo "garimpo-fuzz-targets: verified no fuzz targets" >&2
          exit 1
        fi
      '';

  binSh = pkgs.runCommand "garimpo-fuzz-bin-sh" { } ''
    mkdir --parents "$out/bin"
    ln --symbolic ${pkgs.runtimeShell} "$out/bin/sh"
  '';

  uncheckedFuzzImage = pkgs.dockerTools.buildLayeredImage {
    name = "garimpo-fuzz";
    tag = "local";
    contents = [
      fuzzTargets
      runnerEntrypoint
      binSh
    ];
    extraCommands = ''
      rm --recursive --force corpus dict
      cp --recursive --dereference --no-preserve=mode ${fuzzTargets}/corpus corpus
      cp --recursive --dereference --no-preserve=mode ${fuzzTargets}/dict dict
      mkdir --parents data tmp
      chmod 1777 tmp
    '';
    config = {
      Entrypoint = [ "${lib.getExe runnerEntrypoint}" ];
      User = "65532:65532";
      Env = [
        "PATH=/bin"
        "SERVICE_VERSION=${revision}"
        "RUST_BACKTRACE=1"
      ];
      Labels = {
        "org.opencontainers.image.revision" = revision;
        "org.opencontainers.image.source" = homepage;
      };
    };
  };

  expectedTargetsFile = pkgs.writeText "garimpo-fuzz-expected-targets" (
    lib.concatMapStrings (name: "${name}\n") declaredTargets
  );
  expectedDictFilesFile = pkgs.writeText "garimpo-fuzz-expected-dicts" (
    lib.concatMapStrings (name: "${name}.dict\n") declaredDictTargets
  );

  verified = import ./verify-image.nix {
    inherit pkgs;
    name = "fuzz";
    uncheckedImage = uncheckedFuzzImage;
    expectedEntrypoint = [ (lib.getExe runnerEntrypoint) ];
    expectedEnv = [
      "PATH=/bin"
      "RUST_BACKTRACE=1"
    ];
    requiredDirs = [
      "data"
      "tmp"
    ];
    checkJobRun = true;
    extraRuntimeInputs = [ pkgs.diffutils ];
    extraChecks = ''
      resolved_sh="$(resolve_in_rootfs "$rootfs/bin/sh")"
      if [ ! -x "$resolved_sh" ]; then
        echo "fuzz image missing executable /bin/sh required by libFuzzer -merge=1" >&2
        exit 1
      fi

      resolved_targets_dir="$(resolve_in_rootfs "$rootfs/targets")"
      if [ ! -d "$resolved_targets_dir" ]; then
        echo "fuzz image missing /targets directory" >&2
        exit 1
      fi
      (
        cd "$resolved_targets_dir"
        find . -maxdepth 1 -mindepth 1 -printf '%f\n' | LC_ALL=C sort
      ) > "$work/actual-targets"
      if ! diff -u ${expectedTargetsFile} "$work/actual-targets"; then
        echo "fuzz image /targets differs from garimpo.toml" >&2
        exit 1
      fi

      if [ ! -d "$rootfs/corpus" ] || [ -L "$rootfs/corpus" ]; then
        echo "fuzz image /corpus must be a real directory, not a symlink" >&2
        exit 1
      fi
      (
        cd "$rootfs/corpus"
        find . -maxdepth 1 -mindepth 1 -type d -printf '%f\n' | LC_ALL=C sort
      ) > "$work/actual-corpora"
      if ! diff -u ${expectedTargetsFile} "$work/actual-corpora"; then
        echo "fuzz image /corpus differs from garimpo.toml" >&2
        exit 1
      fi

      while IFS= read -r name; do
        resolved_target="$(resolve_in_rootfs "$resolved_targets_dir/$name")"
        if [ ! -x "$resolved_target" ]; then
          echo "fuzz image target is not executable: /targets/$name" >&2
          exit 1
        fi
        if [ ! -d "$rootfs/corpus/$name" ] || [ -L "$rootfs/corpus/$name" ]; then
          echo "fuzz image seed corpus must be a real directory: /corpus/$name" >&2
          exit 1
        fi
        if [ -z "$(find "$rootfs/corpus/$name" -maxdepth 1 -type f -print -quit)" ]; then
          echo "fuzz image seed corpus is empty: /corpus/$name" >&2
          exit 1
        fi
      done < ${expectedTargetsFile}

      if [ ! -d "$rootfs/dict" ] || [ -L "$rootfs/dict" ]; then
        echo "fuzz image /dict must be a real directory, not a symlink" >&2
        exit 1
      fi
      (
        cd "$rootfs/dict"
        find . -maxdepth 1 -mindepth 1 -printf '%f\n' | LC_ALL=C sort
      ) > "$work/actual-dicts"
      if [ ! -s "$work/actual-dicts" ]; then
        echo "fuzz image /dict must not be empty" >&2
        exit 1
      fi
      while IFS= read -r dict_file; do
        case "$dict_file" in
          *.dict)
            target_name="''${dict_file%.dict}"
            if ! grep --quiet --fixed-strings --line-regexp "$target_name" \
              ${expectedTargetsFile}
            then
              echo "fuzz image dictionary has no matching target: /dict/$dict_file" >&2
              exit 1
            fi
            ;;
          *)
            echo "fuzz image /dict entry must end with .dict: /dict/$dict_file" >&2
            exit 1
            ;;
        esac
        if [ ! -f "$rootfs/dict/$dict_file" ] || [ -L "$rootfs/dict/$dict_file" ]; then
          echo "fuzz image dictionary must be a regular file: /dict/$dict_file" >&2
          exit 1
        fi
        if [ ! -s "$rootfs/dict/$dict_file" ]; then
          echo "fuzz image dictionary is empty: /dict/$dict_file" >&2
          exit 1
        fi
      done < "$work/actual-dicts"
      while IFS= read -r dict_file; do
        if ! grep --quiet --fixed-strings --line-regexp "$dict_file" "$work/actual-dicts"; then
          echo "fuzz image missing dictionary declared in garimpo.toml: /dict/$dict_file" >&2
          exit 1
        fi
      done < ${expectedDictFilesFile}
    '';
  };
  inherit (verified) verifyScript image;

  check =
    pkgs.runCommand "garimpo-fuzz-image-check"
      {
        nativeBuildInputs = [
          pkgs.coreutils
          pkgs.findutils
          runnerEntrypoint
        ];
      }
      ''
        ${lib.getExe verifyScript} ${image}

        data_dir="$TMPDIR/data"
        tmp_dir="$TMPDIR/tmp"
        mkdir -p "$data_dir" "$tmp_dir"
        for smoke_target in cbor_reader garimpo_toml; do
          smoke_start="$SECONDS"
          smoke_dict=""
          if [ -f "${fuzzTargets}/dict/$smoke_target.dict" ]; then
            smoke_dict="${fuzzTargets}/dict/$smoke_target.dict"
          fi
          GARIMPO_RUN_ID="smoke-$smoke_target" \
          GARIMPO_PROJECT="garimpo" \
          GARIMPO_TARGET="$smoke_target" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="0123456789abcdef0123456789abcdef01234567" \
          GARIMPO_TIME_BUDGET_SECONDS="1" \
          GARIMPO_SEED_CORPUS_DIR="${fuzzTargets}/corpus/$smoke_target" \
          GARIMPO_DICT_PATH="$smoke_dict" \
          GARIMPO_DATA_DIR="$data_dir" \
          TMPDIR="$tmp_dir" \
          HOME="$tmp_dir" \
            garimpo-job-run "${fuzzTargets}/targets/$smoke_target" -max_len=8192 -timeout=10
          smoke_elapsed=$((SECONDS - smoke_start))
          if [ "$smoke_elapsed" -gt 20 ]; then
            echo "garimpo-job-run smoke run exceeded 20s for $smoke_target: ''${smoke_elapsed}s" >&2
            exit 1
          fi
          corpus_out="$data_dir/projects/garimpo/corpus/$smoke_target"
          if [ -z "$(find "$corpus_out" -type f -print -quit)" ]; then
            echo "garimpo-job-run smoke run left no corpus files for $smoke_target" >&2
            exit 1
          fi
          merge_id="0193a1b2c3d4700080000123456789ab"
          merge_stage="$data_dir/projects/garimpo/corpus/.merge-$merge_id-$smoke_target"
          merge_control="$merge_stage.control"
          mkdir --parents "$merge_stage"
          "${fuzzTargets}/targets/$smoke_target" \
            -merge=1 \
            "-merge_control_file=$merge_control" \
            "$merge_stage" \
            "$corpus_out"
          if [ -z "$(find "$merge_stage" -maxdepth 1 -type f -print -quit)" ]; then
            echo "libFuzzer -merge=1 produced empty staging corpus for $smoke_target" >&2
            exit 1
          fi
          rm --recursive --force "$merge_stage" "$merge_control"
        done

        touch "$out"
      '';
in
{
  inherit
    fuzzBuilt
    fuzzTargets
    image
    check
    ;
}
