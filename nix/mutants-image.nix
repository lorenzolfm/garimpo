{
  pkgs,
  craneLib,
  toolchain,
  src,
  garimpoToml,
  revision,
  homepage,
  runnerEntrypoint,
}:
let
  inherit (pkgs) lib;

  manifest = builtins.fromTOML (builtins.readFile garimpoToml);
  mutationTargets = manifest.mutation_targets or [ ];
  garimpoMutants = lib.findFirst (target: target.name == "garimpo-mutants") null mutationTargets;
  scopeArgs =
    assert lib.assertMsg (
      garimpoMutants != null
    ) "garimpo.toml: missing mutation_targets entry named garimpo-mutants";
    assert lib.assertMsg (
      (garimpoMutants.tool or null) == "cargo_mutants"
    ) "garimpo.toml: garimpo-mutants tool must be cargo_mutants";
    assert lib.assertMsg (
      (garimpoMutants.nix_flake_attr or null) == "mutantsImage"
    ) "garimpo.toml: garimpo-mutants nix_flake_attr must be mutantsImage";
    (lib.optionals (garimpoMutants ? package && garimpoMutants.package != null) [
      "--package"
      garimpoMutants.package
    ])
    ++ (garimpoMutants.scope or [ ]);

  vendor = craneLib.vendorCargoDeps { inherit src; };

  tools = [
    runnerEntrypoint
    toolchain
    pkgs.cargo-mutants
    pkgs.cargo-nextest
    pkgs.protobuf
    pkgs.stdenv.cc
    pkgs.coreutils
    pkgs.bash
    pkgs.findutils
    pkgs.gnugrep
    pkgs.procps
  ];

  workspace = pkgs.runCommand "garimpo-mutants-workspace" { nativeBuildInputs = tools; } ''
    set -euo pipefail
    mkdir --parents "$out/workspace"
    cp --recursive --no-preserve=mode ${src}/. "$out/workspace/"
    printf '\n' >> "$out/workspace/.cargo/config.toml"
    cat ${vendor}/config.toml >> "$out/workspace/.cargo/config.toml"

    export HOME="$TMPDIR"
    export CARGO_NET_OFFLINE=true
    export CARGO_TARGET_DIR="$TMPDIR/target"

    cd "$out/workspace"
    cargo metadata --offline --locked --format-version 1 > /dev/null
    cargo mutants --list ${lib.escapeShellArgs scopeArgs} > "$TMPDIR/mutants"
    test -s "$TMPDIR/mutants"
  '';

  uncheckedMutantsImage = pkgs.dockerTools.buildLayeredImage {
    name = "garimpo-mutants";
    tag = "local";
    contents = [
      pkgs.dockerTools.binSh
      pkgs.dockerTools.fakeNss
      runnerEntrypoint
    ];
    extraCommands = ''
      cp --recursive --no-preserve=mode ${workspace}/workspace workspace
      mkdir --parents data tmp
      chmod 1777 tmp
    '';
    config = {
      Entrypoint = [ "${lib.getExe runnerEntrypoint}" ];
      WorkingDir = "/workspace";
      User = "65532:65532";
      Env = [
        "PATH=${lib.makeBinPath tools}:/bin"
        "SERVICE_VERSION=${revision}"
        "CARGO_NET_OFFLINE=true"
        "CARGO_PROFILE_TEST_DEBUG=0"
        "CARGO_INCREMENTAL=0"
        "GARIMPO_CARGO_VENDOR=${vendor}"
        "NEXTEST_TEST_THREADS=4"
        "RUST_BACKTRACE=1"
      ];
      Labels = {
        "org.opencontainers.image.revision" = revision;
        "org.opencontainers.image.source" = homepage;
      };
    };
  };

  verifyScript = pkgs.writeShellApplication {
    name = "verify-garimpo-mutants-image";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.findutils
      pkgs.gnugrep
      pkgs.gnused
      pkgs.gnutar
      pkgs.gzip
      pkgs.jq
    ];
    text = ''
      if [ "$#" -ne 1 ]; then
        echo "usage: verify-garimpo-mutants-image <image.tar.gz>" >&2
        exit 2
      fi

      tarball="$1"
      if [ ! -f "$tarball" ]; then
        echo "mutants image tarball not found: $tarball" >&2
        exit 1
      fi

      work="$(mktemp --directory)"
      trap 'chmod -R u+w "$work" 2>/dev/null || true; rm -rf "$work"' EXIT

      tar --extract --gzip --file "$tarball" --directory "$work"

      manifest_ok='type == "array" and length == 1'
      manifest_ok+=' and (.[0].Config | type == "string" and length > 0)'
      manifest_ok+=' and (.[0].Layers | type == "array" and length > 0)'
      if ! jq -e "$manifest_ok" "$work/manifest.json" >/dev/null; then
        echo "mutants image manifest.json is missing expected Config or Layers" >&2
        exit 1
      fi

      config="$work/$(jq -r '.[0].Config' "$work/manifest.json")"
      user="$(jq -r '.config.User // ""' "$config")"
      if [ "$user" != "65532:65532" ]; then
        echo "expected mutants image default User 65532:65532, got: $user" >&2
        exit 1
      fi

      workdir="$(jq -r '.config.WorkingDir // ""' "$config")"
      if [ "$workdir" != "/workspace" ]; then
        echo "expected mutants image WorkingDir /workspace, got: $workdir" >&2
        exit 1
      fi

      entrypoint="$(jq -r '(.config.Entrypoint // [])[0] // ""' "$config")"
      if [ "$entrypoint" != "${lib.getExe runnerEntrypoint}" ]; then
        echo "unexpected mutants image Entrypoint: $entrypoint" >&2
        exit 1
      fi

      for expected_env in \
        'CARGO_NET_OFFLINE=true' \
        'CARGO_PROFILE_TEST_DEBUG=0' \
        'CARGO_INCREMENTAL=0' \
        'NEXTEST_TEST_THREADS=4' \
        'RUST_BACKTRACE=1'; do
        if ! jq -e --arg v "$expected_env" '.config.Env | index($v) != null' "$config" >/dev/null
        then
          echo "mutants image missing expected Env entry: $expected_env" >&2
          exit 1
        fi
      done

      if ! jq -e '.config.Env | any(startswith("SERVICE_VERSION=") and length > 16)' \
        "$config" >/dev/null
      then
        echo "mutants image missing non-empty SERVICE_VERSION Env entry" >&2
        exit 1
      fi

      if ! jq -e '.config.Env | any(startswith("PATH=") and length > 5)' "$config" >/dev/null
      then
        echo "mutants image missing PATH Env entry" >&2
        exit 1
      fi
      path_env="$(
        jq -r '.config.Env[] | select(startswith("PATH=")) | ltrimstr("PATH=")' "$config" |
          head -n 1
      )"
      vendor_env="$(
        jq -r \
          '.config.Env[] | select(startswith("GARIMPO_CARGO_VENDOR="))
           | ltrimstr("GARIMPO_CARGO_VENDOR=")' \
          "$config" | head -n 1
      )"
      if [ -z "$vendor_env" ]; then
        echo "mutants image missing GARIMPO_CARGO_VENDOR Env entry" >&2
        exit 1
      fi

      for expected_label in \
        'org.opencontainers.image.revision' \
        'org.opencontainers.image.source'; do
        if ! jq -e --arg k "$expected_label" \
          '(.config.Labels[$k] | type == "string" and length > 0)' "$config" >/dev/null
        then
          echo "mutants image missing non-empty OCI label: $expected_label" >&2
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
        echo "mutants image missing executable /bin/garimpo-job-run" >&2
        exit 1
      fi

      IFS=':' read -r -a path_dirs <<< "$path_env"
      for required_tool in cargo cargo-mutants cargo-nextest protoc; do
        tool_found=0
        for dir in "''${path_dirs[@]}"; do
          [ -n "$dir" ] || continue
          candidate="$(resolve_in_rootfs "$rootfs$dir/$required_tool")"
          if [ -x "$candidate" ]; then
            tool_found=1
            break
          fi
        done
        if [ "$tool_found" -ne 1 ]; then
          echo "mutants image PATH missing executable tool: $required_tool" >&2
          exit 1
        fi
      done

      if [ ! -d "$rootfs/data" ] || [ -L "$rootfs/data" ] ||
        [ ! -d "$rootfs/tmp" ] || [ -L "$rootfs/tmp" ]; then
        echo "mutants image missing /data or /tmp directories" >&2
        exit 1
      fi
      tmp_mode="$(stat --format '%a' "$rootfs/tmp")"
      if [ "$tmp_mode" != "1777" ]; then
        echo "expected mutants image /tmp mode 1777, got: $tmp_mode" >&2
        exit 1
      fi

      if [ ! -d "$rootfs/workspace" ] || [ -L "$rootfs/workspace" ]; then
        echo "mutants image /workspace must be a real directory" >&2
        exit 1
      fi
      for required_file in \
        Cargo.toml \
        Cargo.lock \
        garimpo.toml \
        keytext/src/lib.rs \
        .cargo/config.toml \
        .cargo/mutants.toml \
        .config/nextest.toml; do
        if [ ! -f "$rootfs/workspace/$required_file" ]; then
          echo "mutants image missing /workspace/$required_file" >&2
          exit 1
        fi
        if [ ! -w "$rootfs/workspace/$required_file" ]; then
          echo "mutants image /workspace/$required_file is missing u+w mode bit" >&2
          exit 1
        fi
      done
      if ! grep --quiet --fixed-strings '[source.crates-io]' \
        "$rootfs/workspace/.cargo/config.toml"
      then
        echo "mutants image .cargo/config.toml does not configure [source.crates-io]" >&2
        exit 1
      fi
      vendor_dir="$(
        sed -nE 's/^directory = "([^"]+)"$/\1/p' "$rootfs/workspace/.cargo/config.toml" |
          head -n 1
      )"
      if [ -z "$vendor_dir" ]; then
        echo "mutants image .cargo/config.toml missing vendored crate directory" >&2
        exit 1
      fi
      case "$vendor_dir" in
        "$vendor_env" | "$vendor_env"/*) ;;
        *)
          echo "mutants image vendor dir ($vendor_dir) is outside $vendor_env" >&2
          exit 1
          ;;
      esac
      resolved_vendor="$(resolve_in_rootfs "$rootfs$vendor_dir")"
      if [ ! -d "$resolved_vendor" ]; then
        echo "mutants image missing vendored crate directory in rootfs: $vendor_dir" >&2
        exit 1
      fi
      sample_crate="$(find "$resolved_vendor" -mindepth 1 -maxdepth 1 -print -quit)"
      if [ -z "$sample_crate" ]; then
        echo "mutants image vendored crate directory is empty: $vendor_dir" >&2
        exit 1
      fi
      resolved_crate="$(resolve_in_rootfs "$sample_crate")"
      if [ ! -f "$resolved_crate/Cargo.toml" ]; then
        echo "mutants image vendored crate missing Cargo.toml in rootfs: $sample_crate" >&2
        exit 1
      fi
    '';
  };

  image = pkgs.runCommand "garimpo-mutants-image.tar.gz" { } ''
    ${lib.getExe verifyScript} ${uncheckedMutantsImage}
    ln -s ${uncheckedMutantsImage} "$out"
  '';

  check =
    pkgs.runCommand "garimpo-mutants-image-check"
      {
        nativeBuildInputs = tools ++ [
          pkgs.diffutils
          pkgs.jq
        ];
      }
      ''
        set -euo pipefail
        ${lib.getExe verifyScript} ${image}

        data_dir="$TMPDIR/data"
        tmp_dir="$TMPDIR/tmp"
        work_dir="$TMPDIR/workspace"
        mkdir --parents "$data_dir" "$tmp_dir"
        cp --recursive --no-preserve=mode "${workspace}/workspace" "$work_dir"

        (
          cd "$work_dir"
          find . -type f -print0 | LC_ALL=C sort --zero-terminated | xargs -0 sha256sum
        ) > "$TMPDIR/work-before"

        cd "$work_dir"
        GARIMPO_RUN_ID="smoke-1" \
        GARIMPO_PROJECT="garimpo" \
        GARIMPO_TARGET="garimpo-mutants" \
        GARIMPO_KIND="mutation" \
        GARIMPO_COMMIT_SHA="0123456789abcdef0123456789abcdef01234567" \
        GARIMPO_DATA_DIR="$data_dir" \
        TMPDIR="$tmp_dir" \
        HOME="$tmp_dir" \
        CARGO_NET_OFFLINE=true \
        CARGO_PROFILE_TEST_DEBUG=0 \
        CARGO_INCREMENTAL=0 \
        NEXTEST_TEST_THREADS=2 \
          garimpo-job-run cargo mutants --package keytext --jobs 1

        (
          cd "$work_dir"
          find . -type f -print0 | LC_ALL=C sort --zero-terminated | xargs -0 sha256sum
        ) > "$TMPDIR/work-after"
        if ! diff -u "$TMPDIR/work-before" "$TMPDIR/work-after"; then
          echo "garimpo-job-run mutation smoke run modified /workspace" >&2
          exit 1
        fi

        report_dir="$data_dir/projects/garimpo/reports/smoke-1"
        if [ ! -s "$report_dir/outcomes.json" ]; then
          echo "garimpo-job-run mutation smoke run left no outcomes.json" >&2
          exit 1
        fi
        if [ ! -s "$report_dir/mutants.json" ]; then
          echo "garimpo-job-run mutation smoke run left no mutants.json" >&2
          exit 1
        fi
        if ! jq -e '(.outcomes | type == "array" and length > 0)' "$report_dir/outcomes.json" \
          >/dev/null
        then
          echo "garimpo-job-run mutation smoke run outcomes.json has no outcomes" >&2
          exit 1
        fi
        if ! jq -e 'type == "array" and length > 0' "$report_dir/mutants.json" >/dev/null; then
          echo "garimpo-job-run mutation smoke run mutants.json has no mutants" >&2
          exit 1
        fi

        touch "$out"
      '';
in
{
  inherit
    vendor
    workspace
    image
    check
    ;
}
