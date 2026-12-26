{
  pkgs,
  files,
  jobs,
  programs,
  fuzzTested,
}:
let
  inherit (pkgs) lib;

  lists = files.reads // files.programs;
  buildOf = jobs // programs;

  provenBy = {
    clippy = "testOnlyQueries";
    server = "testOnlyQueries";
    test = "clippy";
  };
  sameFiles = one: other: lib.fileset.toList one == lib.fileset.toList other;
  isProven =
    check: part: fileset:
    provenBy ? ${check}
    && lists.${provenBy.${check}} ? ${part}
    && sameFiles fileset lists.${provenBy.${check}}.${part};

  onlyFuzzReads = [
    "test-without-corpus"
    "test-without-fuzzTargets"
  ];

  parts = lib.concatMapAttrs (
    check: list:
    lib.mapAttrs' (part: _: {
      name = "${check}-without-${part}";
      value = { inherit check part; };
    }) (lib.filterAttrs (part: fileset: !isProven check part fileset) list)
  ) lists;

  failures = lib.mapAttrs (
    name:
    { check, part }:
    let
      build = if lib.elem name onlyFuzzReads then fuzzTested else buildOf.${check};
    in
    pkgs.testers.testBuildFailure (build.overrideAttrs { src = files.sourceWithout check part; })
  ) parts;

  builds = failures // {
    fuzz-tests-with-every-part = fuzzTested;
  };
in
assert lib.assertMsg (lib.all (
  name: parts ? ${name}
) onlyFuzzReads) "nix/filters.nix: onlyFuzzReads names a part that isn't in nix/files.nix";
pkgs.linkFarm "garimpo-checks-without-a-part" builds // builds
