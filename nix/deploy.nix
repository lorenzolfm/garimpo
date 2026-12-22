{
  pkgs,
  root,
  revision,
  images,
  publicPackages,
  batchImages,
  batchChecks,
  ci,
}:
let
  inherit (pkgs) lib;
  inherit (import ./crate-dirs.nix { inherit lib root; }) crateDirsOf;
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
    OBSERVER_INPUTS = lib.concatStringsSep " " (
      map
        (
          file:
          assert lib.assertMsg (builtins.pathExists (
            root + "/${file}"
          )) "nix/deploy.nix: no observer source ${file}";
          file
        )
        [
          "worker/src/daemon_observer.rs"
          "worker/src/headroom.rs"
          "worker/src/resources.rs"
        ]
    );
    ANALYST_INPUTS = inputsOf "analyst" "nix/analyst-image.nix";
  };
  migrationsOnlyGrow = import ./migrations-only-grow.nix { inherit pkgs; };

  scripts = lib.mapAttrs (_: script: builtins.readFile ./push-images.sh + script) {
    deploy = builtins.readFile ./deploy.sh;
    publish-batch-images = builtins.readFile ./publish-batch-images.sh;
  };
  pushes = name: images: {
    REVISION = revision;
    IMAGES = pkgs.linkFarm name images;
    ROOTS = "/nix/var/nix/gcroots/deploy";
  };
in
{
  deploy = pkgs.writeShellApplication {
    name = "deploy";
    runtimeInputs = [
      pkgs.cachix
      pkgs.coreutils
      pkgs.gh
      pkgs.git
      pkgs.gnugrep
      pkgs.openssh
      pkgs.python3
      pkgs.skopeo
      migrationsOnlyGrow
    ];
    runtimeEnv =
      inputs
      // pushes "garimpo-images" images
      // {
        PACKAGES = pkgs.linkFarm "garimpo-public-packages" publicPackages;
      };
    text = scripts.deploy;
  };

  publishBatchImages = pkgs.writeShellApplication {
    name = "publish-batch-images";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.git
      pkgs.skopeo
    ];
    runtimeEnv = pushes "garimpo-batch-images" batchImages;
    derivationArgs.batchChecks = batchChecks;
    text = scripts.publish-batch-images;
  };

  check = import ./deploy-check.nix {
    inherit
      pkgs
      inputs
      migrationsOnlyGrow
      scripts
      ci
      ;
    images = lib.attrNames images;
    publicPackages = lib.attrNames publicPackages;
    batchImages = lib.attrNames batchImages;
  };
}
