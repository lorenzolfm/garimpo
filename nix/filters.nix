{
  pkgs,
  files,
  jobs,
  programs,
  checkedPrograms ? { },
  fuzzTested,
}:
let
  inherit (pkgs) lib;

  lists = files.reads // files.programs;
  allPrograms = programs // checkedPrograms;
  buildOf = lib.intersectAttrs files.reads jobs // allPrograms;

  overlappingLists = lib.intersectLists (lib.attrNames files.reads) (lib.attrNames files.programs);
  overlappingPrograms = lib.intersectLists (lib.attrNames programs) (lib.attrNames checkedPrograms);
  unknownCheckedPrograms = lib.filter (name: !(files.programs ? ${name})) (
    lib.attrNames checkedPrograms
  );
  missingBuilds = lib.filter (name: !(buildOf ? ${name})) (lib.attrNames lists);

  provenBy = {
    clippy = [
      "clippyIsolated"
      "testOnlyQueries"
    ];
    server = [ "testOnlyQueries" ];
    test = [ "clippy" ];
  };
  unknownProvenBy = lib.filter (name: !(lists ? ${name})) (lib.attrNames provenBy);
  invalidTargetLists = lib.filter (
    name:
    let
      targets = provenBy.${name};
    in
    !(
      builtins.isList targets
      && targets != [ ]
      && lib.all builtins.isString targets
      && builtins.length (lib.unique targets) == builtins.length targets
    )
  ) (lib.attrNames provenBy);
  allTargets = lib.unique (lib.concatLists (lib.attrValues provenBy));
  unknownTargets = lib.filter (target: !(lists ? ${target})) allTargets;

  provenNodes = lib.attrNames provenBy;
  reachStep =
    reached: _: lib.unique (reached ++ lib.concatMap (node: provenBy.${node} or [ ]) reached);
  reachableFrom = start: builtins.foldl' reachStep provenBy.${start} provenNodes;
  cyclicProvenBy = lib.filter (name: lib.elem name (reachableFrom name)) provenNodes;

  sameFiles = one: other: lib.fileset.toList one == lib.fileset.toList other;
  provesPart =
    check: target:
    lib.any (
      part: lists.${target} ? ${part} && sameFiles lists.${check}.${part} lists.${target}.${part}
    ) (lib.attrNames lists.${check});
  unusedProvenBy = lib.concatLists (
    lib.mapAttrsToList (
      check: targets:
      map (target: "${check}->${target}") (lib.filter (target: !(provesPart check target)) targets)
    ) provenBy
  );
  isProven =
    check: part: fileset:
    lib.any (target: lists.${target} ? ${part} && sameFiles fileset lists.${target}.${part}) (
      provenBy.${check} or [ ]
    );

  onlyFuzzReads = [
    "test-without-corpus"
    "test-without-dict"
    "test-without-fuzzTargets"
  ];

  parts = lib.concatMapAttrs (
    check: list:
    lib.mapAttrs' (part: _: {
      name = "${check}-without-${part}";
      value = { inherit check part; };
    }) (lib.filterAttrs (part: fileset: !isProven check part fileset) list)
  ) lists;

  unusedCheckedPrograms = lib.filter (
    name: !(lib.any (entry: entry.check == name) (lib.attrValues parts))
  ) (lib.attrNames checkedPrograms);

  failures = lib.mapAttrs (
    name:
    { check, part }:
    let
      build = if lib.elem name onlyFuzzReads then fuzzTested else buildOf.${check};
    in
    pkgs.testers.testBuildFailure (build.overrideAttrs { src = files.sourceWithout check part; })
  ) parts;

  positiveControls =
    lib.mapAttrs' (name: build: lib.nameValuePair "${name}-with-every-part" build) checkedPrograms
    // {
      fuzz-tests-with-every-part = fuzzTested;
    };

  builds = failures // positiveControls;
in
assert lib.assertMsg (overlappingLists == [ ]) (
  "nix/filters.nix: nix/files.nix reads and programs both name: " + toString overlappingLists
);
assert lib.assertMsg (overlappingPrograms == [ ]) (
  "nix/filters.nix: programs and checkedPrograms both name: " + toString overlappingPrograms
);
assert lib.assertMsg (unknownCheckedPrograms == [ ]) (
  "nix/filters.nix: checkedPrograms keys not in nix/files.nix programs: "
  + toString unknownCheckedPrograms
);
assert lib.assertMsg (missingBuilds == [ ]) (
  "nix/filters.nix: checks in nix/files.nix missing from builds: " + toString missingBuilds
);
assert lib.assertMsg (unknownProvenBy == [ ]) (
  "nix/filters.nix: provenBy keys not in nix/files.nix: " + toString unknownProvenBy
);
assert lib.assertMsg (invalidTargetLists == [ ]) (
  "nix/filters.nix: provenBy values must be non-empty lists of unique strings: "
  + toString invalidTargetLists
);
assert lib.assertMsg (unknownTargets == [ ]) (
  "nix/filters.nix: provenBy targets not in nix/files.nix: " + toString unknownTargets
);
assert lib.assertMsg (cyclicProvenBy == [ ]) (
  "nix/filters.nix: provenBy contains a cycle: " + toString cyclicProvenBy
);
assert lib.assertMsg (unusedProvenBy == [ ]) (
  "nix/filters.nix: provenBy edges share no identical parts: " + toString unusedProvenBy
);
assert lib.assertMsg (unusedCheckedPrograms == [ ]) (
  "nix/filters.nix: checkedPrograms has no direct filter tests: " + toString unusedCheckedPrograms
);
assert lib.assertMsg (lib.all (
  name: parts ? ${name}
) onlyFuzzReads) "nix/filters.nix: onlyFuzzReads names a part that isn't in nix/files.nix";
pkgs.linkFarm "garimpo-checks-without-a-part" builds // builds
