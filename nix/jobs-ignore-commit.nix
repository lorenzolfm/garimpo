{
  pkgs,
  system,
  root,
  inputs,
  files,
  jobs,
  rustBuilds,
}:
let
  inherit (pkgs) lib;

  otherCommitWithout =
    missing:
    let
      tree = lib.fileset.toSource {
        inherit root;
        fileset = lib.fileset.difference root missing;
      };
      flake = (import "${tree}/flake.nix").outputs (
        inputs
        // {
          self = flake // {
            outPath = "${tree}";
            rev = "89abcdef0123456789abcdef0123456789abcdef";
          };
        }
      );
    in
    flake;
  withoutUnread = otherCommitWithout files.unread;
  withoutFrontend = otherCommitWithout (root + "/frontend");

  derivationOf = build: builtins.unsafeDiscardStringContext build.drvPath;
  report =
    here: there:
    lib.concatStrings (
      lib.mapAttrsToList (
        name: build:
        lib.optionalString (derivationOf build != derivationOf there.${name}) ''
          ${name}:
            ${derivationOf build}
            ${derivationOf there.${name}}
        ''
      ) here
    );

  compared =
    name: changed:
    pkgs.runCommand "garimpo-${name}-ignore-commit"
      {
        inherit changed;
        passAsFile = [ "changed" ];
      }
      ''
        if [ -s "$changedPath" ]; then
          cat "$changedPath" >&2
          echo "each derivation above differs in another commit that changes nothing it reads, so" \
            "every commit builds it again. nix/files.nix lists what each check reads." \
            "Compare the two with nix derivation show" >&2
          exit 1
        fi
        touch "$out"
      '';

  read = removeAttrs jobs (map (name: "lint.${name}") files.textChecks);
  isQuickstart = name: name == "server.quickstart";
  isWorkerTest = lib.hasPrefix "nixos";
  jobsThat = matches: lib.filterAttrs (name: _: matches name) read;
  vmTests = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
    quickstart = jobsThat isQuickstart;
    worker = jobsThat isWorkerTest;
  };
  others = jobsThat (name: !isQuickstart name && !isWorkerTest name);
  differences = here: report here withoutUnread.lib.jobsInParts.${system};
in
assert lib.assertMsg (
  builtins.attrNames withoutFrontend.checks.${system} != [ ]
) "Listing checks must work without frontend/. Keep derivation paths lazy during discovery.";
assert lib.assertMsg (
  !lib.elem { } (lib.attrValues vmTests ++ [ rustBuilds ])
) "nix/jobs-ignore-commit.nix: no Rust build or no VM test to compare";
compared "jobs" (differences others + report rustBuilds withoutFrontend.lib.rustBuilds.${system})
// {
  vmTests = lib.mapAttrs (name: tests: compared "${name}-vm-tests" (differences tests)) vmTests;
}
