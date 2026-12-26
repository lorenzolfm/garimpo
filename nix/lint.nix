{ pkgs, checks }:
let
  inherit (pkgs) lib;

  program =
    name: check:
    lib.getExe (
      pkgs.writeShellApplication {
        inherit name;
        inherit (check) text;
        runtimeInputs = check.tools;
        runtimeEnv = check.env or { };
        inheritPath = false;
      }
    );

  start =
    name: check: src:
    "start ${name} alone ${name} ${program name check} ${src}\n";

  run =
    name: attributes: starts:
    pkgs.runCommand name attributes ''
      ${import ./side-by-side.nix}

      alone() {
        export HOME="$NIX_BUILD_TOP/$1" TMPDIR="$NIX_BUILD_TOP/$1"
        mkdir "$HOME"
        cd "''${3:-$HOME}"
        exec "$2"
      }

      ${starts}
      finish "these checks failed"
      touch "$out"
    '';

  one =
    name: check:
    run "garimpo-lint-${name}" { src = check.src or null; } (start name check ''"''${src:-}"'');
in
run "garimpo-lint" { passthru = lib.mapAttrs one checks; } (
  lib.concatStrings (lib.mapAttrsToList (name: check: start name check (check.src or "")) checks)
)
