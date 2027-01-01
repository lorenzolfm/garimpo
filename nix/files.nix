{ lib, root }:
let
  inherit (lib) fileset;
  inherit (import ./crate-dirs.nix { inherit lib root; }) closureOf memberDirs;

  at = path: root + "/${path}";
  present = paths: fileset.unions (map (path: fileset.maybeMissing (at path)) paths);
  matching = matches: fileset.fileFilter matches root;
  typed = extension: matching (file: file.hasExt extension);
  namesIn = files: map (lib.path.removePrefix root) (fileset.toList files);

  rust = typed "rs";
  rustIn = paths: fileset.intersection rust (present paths);
  codeOf =
    crates:
    rustIn (
      lib.concatMap (crate: [
        "${crate}/build.rs"
        "${crate}/src"
      ]) crates
    );
  cratesOutside = package: lib.subtractLists (closureOf package) memberDirs;
  tests = rustIn (map (crate: "${crate}/tests") memberDirs);
  integrationTests = lib.filter (
    file: builtins.match "\\./(.+/)?tests/([^/]+|[^/]+/main)\\.rs" file != null
  ) (namesIn tests);
  fuzzTargets = at "fuzz/fuzz_targets";

  manifestsOf =
    crates:
    present (
      [
        "Cargo.lock"
        "Cargo.toml"
      ]
      ++ map (crate: "${crate}/Cargo.toml") crates
    );
  clippyConfigs = present (map (crate: "${crate}/clippy.toml") memberDirs);
  corpus = at "fuzz/corpus";
  proto = at "proto";

  embeddedBy = {
    ".".settings = at ".env";
    database_runtime.migrations = at "migrations";
  };
  cratesWithTheirFiles =
    crates:
    lib.concatMapAttrs (crate: lib.optionalAttrs (lib.elem crate crates)) embeddedBy
    // {
      inherit proto;
      code = codeOf crates;
      manifests = manifestsOf memberDirs;
    };
  package = name: cratesWithTheirFiles (closureOf name);
  workspace = cratesWithTheirFiles memberDirs;
  allTargets = workspace // {
    inherit tests;
    examples = at "examples";
    garimpoToml = at "garimpo.toml";
    probeCases = at "sentinel/tests/probes.toml";
  };

  frontend = fileset.maybeMissing (at "frontend");
  siteFavicon = at "site/favicon.svg";

  text = {
    devLint.files = root;
    lineWidth.files = fileset.difference root (present [
      "README.md"
      "docs"
      "fuzz/corpus"
      "frontend/package-lock.json"
      "prototypes"
      "scripts"
      "site"
    ]);
  };

  reads = {
    actionlint.workflows = at ".github/workflows";
    clippy = allTargets // {
      inherit clippyConfigs;
    };
    clippyFuzz = package "fuzz" // {
      inherit clippyConfigs fuzzTargets;
    };
    clippyIsolated = removeAttrs workspace [ "settings" ] // {
      inherit clippyConfigs;
    };
    fmtNix.nix = typed "nix";
    fmtProto = {
      inherit proto;
    };
    fmtRust = {
      inherit fuzzTargets tests;
      inherit (workspace) code manifests;
      rustfmtConfig = at "rustfmt.toml";
    };
    imageMetadata = {
      verifier = at "scripts/verify-image-metadata.py";
      tests = at "scripts/test-verify-image-metadata.py";
    };
    migrations = {
      dieselConfig = at "diesel.toml";
      migrations = at "migrations";
      schema = at "database/schema/src/schema.rs";
    };
    selectExpressionsAreOneValue = {
      inherit rust;
    };
    shellcheck.scripts = fileset.intersection (typed "sh") (at "scripts");
    test = allTargets // {
      inherit corpus fuzzTargets;
      cargoConfig = at ".cargo/config.toml";
      nextestConfig = at ".config/nextest.toml";
    };
    testOnlyQueries = package "garimpo";
    webCheck = {
      inherit frontend proto siteFavicon;
    };
  };

  programs = {
    server = package "garimpo";
    web = {
      inherit proto;
      frontend = fileset.difference frontend (present [
        "frontend/.prettierignore"
        "frontend/.prettierrc"
        "frontend/scripts/run-tests.js"
        "frontend/tests"
      ]);
    };
    worker = package "garimpo-worker";
  };

  others = {
    inherit workspace;
    fuzzImage = package "fuzz" // {
      inherit corpus fuzzTargets;
    };
    mutants = reads.test // {
      mutantsConfig = at ".cargo/mutants.toml";
    };
    workerBuild = programs.worker // {
      manifests = manifestsOf (closureOf "garimpo-worker");
      toolchain = at "rust-toolchain.toml";
    };
  };

  readByNix = present [
    ".config/ast-grep/comments"
    ".config/migrations-last-release.toml"
    "ci.toml"
    "docs/quickstart.md"
    "flake.lock"
    "flake.nix"
    "nix"
    "prototypes"
    "scripts/check-quickstart.py"
    "scripts/check-sentinel-probes.py"
    "scripts/fake-control-plane.py"
    "scripts/fake-github.py"
    "scripts/test-quickstart.py"
    "vulnix.toml"
  ];
  unread = fileset.difference (present [
    ".config/ast-grep/rule-tests"
    ".config/ast-grep/rules"
    ".envrc"
    ".gitignore"
    "AGENTS.md"
    "LICENSE"
    "NOTICE"
    "README.md"
    "buf.yaml"
    "deny.toml"
    "docs"
    "licenses"
    "llms.txt"
    "scripts/publish.py"
    "sgconfig.yml"
    "site"
  ]) (fileset.union readByNix siteFavicon);

  allLists = lib.attrValues (reads // programs // others);
  claimed = lib.concatMap lib.attrValues allLists;
  unclaimed = namesIn (
    fileset.difference root (
      fileset.unions (
        claimed
        ++ [
          readByNix
          unread
        ]
      )
    )
  );
  strayRust = namesIn (
    fileset.difference rust (
      fileset.unions [
        fuzzTargets
        tests
        workspace.code
      ]
    )
  );

  sourceOf =
    parts:
    fileset.toSource {
      inherit root;
      fileset = fileset.unions (lib.attrValues parts);
    };
in
{
  inherit
    cratesOutside
    integrationTests
    programs
    reads
    unread
    ;
  textChecks = lib.attrNames text;

  sources =
    assert lib.assertMsg (unclaimed == [ ]) (
      "nix/files.nix: no check says that it reads these. Add each to the lists of the checks that"
      + " read it, or to unread if only [${lib.concatStringsSep ", " (lib.attrNames text)}] do:"
      + " ${toString unclaimed}"
    );
    assert lib.assertMsg (strayRust == [ ]) (
      "nix/files.nix: clippy and the tests don't get these Rust files, which are in no crate's src/"
      + " or tests/: ${toString strayRust}"
    );
    lib.mapAttrs (_: sourceOf) (text // reads // programs // others);

  sourceWithout = check: part: sourceOf (removeAttrs (reads // programs).${check} [ part ]);
}
