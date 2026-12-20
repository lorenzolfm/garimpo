{
  pkgs,
  system,
  root,
  inputs,
  rustBuilds,
}:
let
  inherit (pkgs) lib;

  otherTree = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.difference root (root + "/frontend");
  };
  other = (import "${otherTree}/flake.nix").outputs (
    inputs
    // {
      self = other // {
        outPath = "${otherTree}";
        rev = "0123456789abcdef0123456789abcdef01234567";
      };
    }
  );

  derivationOf = build: builtins.unsafeDiscardStringContext build.drvPath;
  here = lib.mapAttrs (_: derivationOf) rustBuilds;
  there = lib.mapAttrs (_: derivationOf) other.lib.rustBuilds.${system};
  changed = lib.filterAttrs (name: derivation: derivation != there.${name}) here;
  report = lib.concatStrings (
    lib.mapAttrsToList (name: derivation: ''
      ${name}:
        ${derivation}
        ${there.${name}}
    '') changed
  );
in
assert lib.assertMsg (
  builtins.attrNames other.checks.${system} != [ ]
) "Listing checks must work without frontend/. Keep derivation paths lazy during discovery.";
assert lib.assertMsg (here != { }) "nix/rust-builds-ignore-commit.nix: no Rust build to compare";
pkgs.runCommand "garimpo-rust-builds-ignore-commit"
  {
    inherit report;
    passAsFile = [ "report" ];
  }
  ''
    if [ -s "$reportPath" ]; then
      cat "$reportPath" >&2
      echo "each derivation above differs in another commit that has no frontend/ and the same" \
        "Rust sources, so a deploy would compile it again for nothing." \
        "Compare the two with nix derivation show" >&2
      exit 1
    fi
    touch "$out"
  ''
