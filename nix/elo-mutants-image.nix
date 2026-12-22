{
  pkgs,
  craneLib,
  runnerEntrypoint,
}:
elo:
let
  src = elo.outPath;
  bitcoind = elo.inputs.nixpkgs.legacyPackages.${pkgs.stdenv.hostPlatform.system}.bitcoind;
  vendor = craneLib.vendorCargoDeps { inherit src; };
  toolchain = builtins.fromTOML (builtins.readFile (src + "/rust-toolchain.toml"));
  rust = pkgs.rust-bin.stable.${toolchain.toolchain.channel}.minimal;
  tools = [
    runnerEntrypoint
    rust
    pkgs.cargo-mutants
    pkgs.cargo-nextest
    pkgs.stdenv.cc
    pkgs.coreutils
    pkgs.bash
    pkgs.procps
  ];
  workspace = pkgs.runCommand "elo-mutants-workspace" { nativeBuildInputs = tools; } ''
    mkdir -p "$out/workspace"
    cd "$out/workspace"
    cp -r --no-preserve=mode ${src}/{.cargo,.config,src,tests,data,docs,site} .
    cp --no-preserve=mode ${src}/{Cargo.*,build.rs,README.md} .
    mkdir fuzz
    cp -r --no-preserve=mode ${src}/fuzz/corpus fuzz/
    cp ${vendor}/config.toml .cargo/config.toml
    export HOME="$TMPDIR" CARGO_NET_OFFLINE=true CARGO_TARGET_DIR="$TMPDIR/target"
    cargo metadata --offline --locked --format-version 1 > /dev/null
    cargo mutants --package elo --list > "$TMPDIR/mutants"
    test -s "$TMPDIR/mutants"
  '';
in
pkgs.dockerTools.buildLayeredImage {
  name = "ghcr.io/lorenzolfm/elo-mutants";
  tag = elo.rev;
  contents = [
    pkgs.dockerTools.binSh
    pkgs.dockerTools.fakeNss
  ];
  extraCommands = ''
    cp -r --no-preserve=mode ${workspace}/workspace workspace
    mkdir -p data tmp
    chmod 1777 tmp
  '';
  config = {
    WorkingDir = "/workspace";
    User = "65532:65532";
    Env = [
      "PATH=${pkgs.lib.makeBinPath tools}"
      "CARGO_NET_OFFLINE=true"
      "CARGO_PROFILE_TEST_DEBUG=0"
      "CARGO_INCREMENTAL=0"
      "BITCOIND=${bitcoind}/bin/bitcoind"
      "BITCOIN_CLI=${bitcoind}/bin/bitcoin-cli"
      "NEXTEST_TEST_THREADS=4"
    ];
    Labels."org.opencontainers.image.revision" = elo.rev;
  };
}
