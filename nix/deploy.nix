{
  pkgs,
  root,
  revision,
  images,
}:
let
  inherit (pkgs) lib;
  crateDirsOf = import ./crate-dirs.nix { inherit lib root; };
  inputsOf =
    crate: image:
    lib.concatStringsSep " " (
      crateDirsOf crate "garimpo-${crate}"
      ++ [
        "proto"
        image
        ".cargo/config.toml"
        "Cargo.lock"
        "Cargo.toml"
        "flake.lock"
        "flake.nix"
        "rust-toolchain.toml"
      ]
    );
  inputs = {
    WORKER_INPUTS = inputsOf "worker" "nix/worker-image.nix";
    ANALYST_INPUTS = inputsOf "analyst" "nix/analyst-image.nix";
  };
  migrationsOnlyGrow = import ./migrations-only-grow.nix { inherit pkgs; };
in
{
  deploy = pkgs.writeShellApplication {
    name = "deploy";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.gh
      pkgs.git
      pkgs.gnugrep
      pkgs.python3
      pkgs.skopeo
      migrationsOnlyGrow
    ];
    runtimeEnv = inputs // {
      REVISION = revision;
      IMAGES = pkgs.linkFarm "garimpo-images" images;
    };
    text = builtins.readFile ./deploy.sh;
  };

  check = import ./deploy-check.nix {
    inherit pkgs inputs migrationsOnlyGrow;
  };
}
