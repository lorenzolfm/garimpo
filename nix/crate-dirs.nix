{ lib, root }:
let
  cargoToml = builtins.fromTOML (builtins.readFile (root + "/Cargo.toml"));
  members = cargoToml.workspace.members;
  memberDirs = lib.unique (lib.optional (cargoToml ? package) "." ++ members);
  depPackageNames =
    attrs:
    lib.mapAttrsToList (
      name: spec: if builtins.isAttrs spec && spec ? package then spec.package else name
    ) attrs;
  tableDeps =
    table:
    let
      runtime = depPackageNames (table.dependencies or { });
      build = depPackageNames (table.build-dependencies or { });
    in
    runtime ++ build;
  readMember =
    member:
    let
      dir = if member == "." then root else root + "/${member}";
      manifest = builtins.fromTOML (builtins.readFile (dir + "/Cargo.toml"));
      targetDeps = builtins.concatMap tableDeps (builtins.attrValues (manifest.target or { }));
      depNames = tableDeps manifest ++ targetDeps;
    in
    {
      name = manifest.package.name;
      value = {
        inherit member;
        deps = lib.unique depNames;
      };
    };
  packagesByName = builtins.listToAttrs (map readMember memberDirs);
  allPackageNames = builtins.attrNames packagesByName;
  step =
    visited: _:
    lib.unique (
      visited
      ++ builtins.concatMap (
        name: builtins.filter (dep: builtins.hasAttr dep packagesByName) packagesByName.${name}.deps
      ) visited
    );
  packageClosureOf = package: builtins.foldl' step [ package ] memberDirs;
  closuresByName = lib.genAttrs allPackageNames packageClosureOf;
  dependentsCount =
    package:
    builtins.length (
      builtins.filter (
        other: other != package && builtins.elem package closuresByName.${other}
      ) allPackageNames
    );
  closureOf =
    package:
    let
      packages = packageClosureOf package;
    in
    lib.sort builtins.lessThan (map (name: packagesByName.${name}.member) packages);
  crateDirsOf =
    dir: package:
    let
      crateDirs = closureOf package;
    in
    assert lib.assertMsg (
      builtins.elem dir crateDirs && lib.all (crate: crate != "" && crate != ".") crateDirs
    ) "nix/crate-dirs.nix: invalid workspace crate directories for ${package}";
    crateDirs;
  splitIsolatedCrates =
    isolatedCrates:
    let
      allKnown = lib.all (crate: builtins.hasAttr crate packagesByName) isolatedCrates;
      sharedUnsorted = builtins.filter (crate: dependentsCount crate >= 2) isolatedCrates;
      parallelIsolatedCrates = builtins.filter (crate: dependentsCount crate < 2) isolatedCrates;
      before = a: b: a != b && builtins.elem a closuresByName.${b};
      sortedShared = lib.toposort before sharedUnsorted;
      sharedIsolatedCrates =
        assert lib.assertMsg (
          sortedShared ? result
        ) "nix/crate-dirs.nix: cyclic workspace dependencies among shared isolated crates";
        sortedShared.result;
      combined = sharedIsolatedCrates ++ parallelIsolatedCrates;
      disjoint = lib.all (crate: !builtins.elem crate parallelIsolatedCrates) sharedIsolatedCrates;
      sameMembers =
        builtins.length combined == builtins.length isolatedCrates
        && lib.sort builtins.lessThan combined == lib.sort builtins.lessThan isolatedCrates;
    in
    assert lib.assertMsg allKnown
      "nix/crate-dirs.nix: isolatedCrates contains an unknown workspace crate";
    assert lib.assertMsg disjoint
      "nix/crate-dirs.nix: shared and parallel isolated crates must be disjoint";
    assert lib.assertMsg sameMembers
      "nix/crate-dirs.nix: shared and parallel isolated crates must match isolatedCrates";
    {
      inherit parallelIsolatedCrates sharedIsolatedCrates;
    };
in
{
  inherit
    closureOf
    crateDirsOf
    memberDirs
    splitIsolatedCrates
    ;
}
