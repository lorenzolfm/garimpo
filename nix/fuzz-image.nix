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
            "$bin" -runs=0 "$out/corpus/$name"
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
          "$target" -runs=0 "$out/corpus/$name"
          "$target" -help=1 >/dev/null 2>&1
          verified_count=$((verified_count + 1))
        done
        if [ "$verified_count" -eq 0 ]; then
          echo "garimpo-fuzz-targets: verified no fuzz targets" >&2
          exit 1
        fi
      '';

  uncheckedFuzzImage = pkgs.dockerTools.buildLayeredImage {
    name = "garimpo-fuzz";
    tag = "local";
    contents = [
      fuzzTargets
      runnerEntrypoint
    ];
    extraCommands = ''
      rm --recursive --force corpus
      cp --recursive --dereference --no-preserve=mode ${fuzzTargets}/corpus corpus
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

  verifyScript = pkgs.writeShellApplication {
    name = "verify-garimpo-fuzz-image";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.diffutils
      pkgs.findutils
      pkgs.gnugrep
      pkgs.gnutar
      pkgs.gzip
      pkgs.jq
    ];
    text = ''
      if [ "$#" -ne 1 ]; then
        echo "usage: verify-garimpo-fuzz-image <image.tar.gz>" >&2
        exit 2
      fi

      tarball="$1"
      if [ ! -f "$tarball" ]; then
        echo "fuzz image tarball not found: $tarball" >&2
        exit 1
      fi

      work="$(mktemp --directory)"
      trap 'chmod -R u+w "$work" 2>/dev/null || true; rm -rf "$work"' EXIT

      tar --extract --gzip --file "$tarball" --directory "$work"

      manifest_ok='type == "array" and length == 1'
      manifest_ok+=' and (.[0].Config | type == "string" and length > 0)'
      manifest_ok+=' and (.[0].Layers | type == "array" and length > 0)'
      if ! jq -e "$manifest_ok" "$work/manifest.json" >/dev/null; then
        echo "fuzz image manifest.json is missing expected Config or Layers" >&2
        exit 1
      fi

      config="$work/$(jq -r '.[0].Config' "$work/manifest.json")"
      user="$(jq -r '.config.User // ""' "$config")"
      if [ "$user" != "65532:65532" ]; then
        echo "expected fuzz image default User 65532:65532, got: $user" >&2
        exit 1
      fi

      entrypoint="$(jq -r '(.config.Entrypoint // [])[0] // ""' "$config")"
      if [ "$entrypoint" != "${lib.getExe runnerEntrypoint}" ]; then
        echo "unexpected fuzz image Entrypoint: $entrypoint" >&2
        exit 1
      fi

      for expected_env in 'PATH=/bin' 'RUST_BACKTRACE=1'; do
        if ! jq -e --arg v "$expected_env" '.config.Env | index($v) != null' "$config" >/dev/null
        then
          echo "fuzz image missing expected Env entry: $expected_env" >&2
          exit 1
        fi
      done

      if ! jq -e '.config.Env | any(startswith("SERVICE_VERSION=") and length > 16)' \
        "$config" >/dev/null
      then
        echo "fuzz image missing non-empty SERVICE_VERSION Env entry" >&2
        exit 1
      fi

      for expected_label in \
        'org.opencontainers.image.revision' \
        'org.opencontainers.image.source'; do
        if ! jq -e --arg k "$expected_label" \
          '(.config.Labels[$k] | type == "string" and length > 0)' "$config" >/dev/null
        then
          echo "fuzz image missing non-empty OCI label: $expected_label" >&2
          exit 1
        fi
      done

      rootfs="$work/rootfs"
      mkdir -p "$rootfs"
      while IFS= read -r layer; do
        tar --extract --preserve-permissions --file "$work/$layer" --directory "$rootfs"
      done < <(jq -r '.[0].Layers[]' "$work/manifest.json")

      resolve_in_rootfs() {
        local entry="$1" target
        if [ -L "$entry" ]; then
          target="$(readlink "$entry")"
          case "$target" in
            /*) printf '%s%s\n' "$rootfs" "$target" ;;
            *) printf '%s/%s\n' "$(dirname "$entry")" "$target" ;;
          esac
        else
          printf '%s\n' "$entry"
        fi
      }

      resolved_bin_dir="$(resolve_in_rootfs "$rootfs/bin")"
      resolved_job_run="$(resolve_in_rootfs "$resolved_bin_dir/garimpo-job-run")"
      if [ ! -x "$resolved_job_run" ]; then
        echo "fuzz image missing executable /bin/garimpo-job-run" >&2
        exit 1
      fi
      if [ ! -d "$rootfs/data" ] || [ -L "$rootfs/data" ] ||
        [ ! -d "$rootfs/tmp" ] || [ -L "$rootfs/tmp" ]; then
        echo "fuzz image missing /data or /tmp directories" >&2
        exit 1
      fi
      tmp_mode="$(stat --format '%a' "$rootfs/tmp")"
      if [ "$tmp_mode" != "1777" ]; then
        echo "expected fuzz image /tmp mode 1777, got: $tmp_mode" >&2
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
    '';
  };

  image = pkgs.runCommand "garimpo-fuzz-image.tar.gz" { } ''
    ${lib.getExe verifyScript} ${uncheckedFuzzImage}
    ln -s ${uncheckedFuzzImage} "$out"
  '';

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
          GARIMPO_RUN_ID="smoke-$smoke_target" \
          GARIMPO_PROJECT="garimpo" \
          GARIMPO_TARGET="$smoke_target" \
          GARIMPO_KIND="fuzz" \
          GARIMPO_COMMIT_SHA="0123456789abcdef0123456789abcdef01234567" \
          GARIMPO_TIME_BUDGET_SECONDS="1" \
          GARIMPO_SEED_CORPUS_DIR="${fuzzTargets}/corpus/$smoke_target" \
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
