{ lib, root }:
let
  crateDirs = import ./crate-dirs.nix { inherit lib root; } "worker" "garimpo-worker";
  sources = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions (
      map (path: root + "/${path}") (
        crateDirs
        ++ [
          "Cargo.lock"
          "Cargo.toml"
          "proto"
          "rust-toolchain.toml"
        ]
      )
    );
  };
in
builtins.substring 0 32 (baseNameOf (builtins.unsafeDiscardStringContext "${sources}"))
