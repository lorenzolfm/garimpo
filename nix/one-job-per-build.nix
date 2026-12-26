{
  pkgs,
  sources,
  jobs,
  shared,
}:
let
  inherit (pkgs) lib;

  sourcePaths = lib.concatMapStrings (source: "${source}\n") (
    map (source: builtins.unsafeDiscardStringContext "${source}") (lib.attrValues sources)
  );
  sharedPaths = lib.concatMapStrings (build: "${build}\n") (
    map (build: builtins.unsafeDiscardStringContext build.drvPath) shared
  );
  derivations = lib.concatStrings (
    lib.mapAttrsToList (
      name: job: "${name} ${builtins.unsafeDiscardOutputDependency job.drvPath}\n"
    ) jobs
  );
in
pkgs.runCommand "garimpo-one-job-per-build" { nativeBuildInputs = [ pkgs.gawk ]; } ''
  gawk --file ${./one-job-per-build.awk} \
    ${pkgs.writeText "garimpo-source-paths" sourcePaths} \
    ${pkgs.writeText "garimpo-shared-builds" sharedPaths} \
    ${pkgs.writeText "garimpo-derivations-of-jobs" derivations}
  touch "$out"
''
