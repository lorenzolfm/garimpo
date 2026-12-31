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

  verified = import ./verify-image.nix {
    inherit pkgs;
    name = "mutants";
    uncheckedImage = uncheckedMutantsImage;
    expectedEntrypoint = [ (lib.getExe runnerEntrypoint) ];
    expectedWorkingDir = "/workspace";
    expectedEnv = [
      "CARGO_NET_OFFLINE=true"
      "CARGO_PROFILE_TEST_DEBUG=0"
      "CARGO_INCREMENTAL=0"
      "NEXTEST_TEST_THREADS=4"
      "RUST_BACKTRACE=1"
    ];
    requiredDirs = [
      "data"
      "tmp"
      "workspace"
    ];
    checkJobRun = true;
    inspectMetadata = true;
    metadataChecks = {
      requiredEnvVars = [
        "PATH"
        "GARIMPO_CARGO_VENDOR"
      ];
      requiredPathTools = [
        "cargo"
        "cargo-mutants"
        "cargo-nextest"
        "protoc"
      ];
      requiredFiles =
        map
          (path: {
            path = "/workspace/${path}";
            writable = true;
          })
          [
            "Cargo.toml"
            "Cargo.lock"
            "garimpo.toml"
            "keytext/src/lib.rs"
            ".cargo/config.toml"
            ".cargo/mutants.toml"
            ".config/nextest.toml"
          ];
      readFiles = [ "/workspace/.cargo/config.toml" ];
      fileContains = [
        {
          path = "/workspace/.cargo/config.toml";
          substring = "[source.crates-io]";
        }
      ];
      cargoVendorCheck = {
        configPath = "/workspace/.cargo/config.toml";
        envVar = "GARIMPO_CARGO_VENDOR";
      };
    };
  };
  inherit (verified) image;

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
        test -f ${image}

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
