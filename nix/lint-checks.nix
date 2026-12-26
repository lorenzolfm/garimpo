{ pkgs, sources }:
let
  check =
    name: frontendOnly: src:
    let
      lint = import ./dev/commands/lint.nix { inherit pkgs frontendOnly; };
    in
    pkgs.runCommand name
      {
        inherit src;
        nativeBuildInputs = lint.tools;
      }
      ''
        set -euo pipefail
        cp -R "$src" repo
        chmod -R u+w repo
        cd repo
        git init --quiet
        git add --force .
        export BUF_CACHE_DIR="$NIX_BUILD_TOP/buf"
        set -- --without-base
        ${lint.text}
        touch "$out"
      '';
in
{
  lint = check "garimpo-lint" false sources.lint;
  lintFrontend = check "garimpo-lint-frontend" true sources.lintFrontend;
}
