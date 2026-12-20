{ pkgs, root }:
let
  inherit (pkgs.lib) fileset;
  frontend = root + "/frontend";
  check =
    name: frontendOnly: files:
    let
      lint = import ./dev/commands/lint.nix { inherit pkgs frontendOnly; };
    in
    pkgs.runCommand name
      {
        src = fileset.toSource {
          inherit root;
          fileset = files;
        };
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
  lint = check "garimpo-lint" false (fileset.difference root (fileset.maybeMissing frontend));
  lintFrontend = check "garimpo-lint-frontend" true (
    fileset.unions [
      frontend
      (root + "/.gitignore")
      (root + "/clippy.toml")
      (root + "/sgconfig.yml")
      (root + "/.config/ast-grep/rules")
    ]
  );
}
