{ pkgs, checks }:
let
  inherit (pkgs) lib;

  programs = lib.mapAttrs (
    name:
    {
      tools,
      text,
      src ? null,
      env ? { },
    }:
    {
      inherit src;
      program = lib.getExe (
        pkgs.writeShellApplication {
          inherit name text;
          runtimeInputs = tools;
          runtimeEnv = env;
          inheritPath = false;
        }
      );
    }
  ) checks;

  start =
    name: program: src:
    "start ${name} alone ${name} ${program} ${src}\n";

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
    name:
    { src, program }:
    run "garimpo-lint-${name}" { inherit src; } (start name program ''"''${src:-}"'');
in
run "garimpo-lint" { passthru = lib.mapAttrs one programs; } (
  lib.concatStrings (
    lib.mapAttrsToList (name: { src, program }: start name program (toString src)) programs
  )
)
