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
  step =
    visited: _:
    lib.unique (
      visited
      ++ builtins.concatMap (
        name: builtins.filter (dep: builtins.hasAttr dep packagesByName) packagesByName.${name}.deps
      ) visited
    );
  closureOf =
    package:
    let
      packages = builtins.foldl' step [ package ] memberDirs;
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
in
{
  inherit closureOf crateDirsOf memberDirs;
}
