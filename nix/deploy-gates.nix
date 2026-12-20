{
  lib,
  ci,
  project,
  system,
  checks,
  packages,
  services,
  deployImages,
  batchImages,
  dev,
}:
let
  stepNamed =
    name:
    lib.findSingle (
      step: step.name == name
    ) (throw "ci.toml has no ${name} step") (throw "ci.toml has two ${name} steps") ci.steps;
  deploy = stepNamed "deploy";
  publish = stepNamed "publish-batch-images";
  otherSteps = lib.filter (step: step.name != deploy.name && step.name != publish.name) ci.steps;

  outputs = lib.mapAttrs' (name: lib.nameValuePair "packages.${system}.${name}") packages;
  built = map (lib.replaceStrings [ "{system}" ] [ system ]) ci.nix.extra_outputs;
  gates = lib.attrNames checks ++ built ++ map (step: step.name) otherSteps;
  paths = map (drv: drv.drvPath);
  jobs = paths (lib.attrValues checks ++ map (name: outputs.${name}) built);
  unknown = lib.subtractLists (lib.attrNames outputs) built;
  batch = paths (
    [ packages.publishBatchImages ]
    ++ packages.publishBatchImages.batchChecks
    ++ lib.attrValues batchImages
  );
  covered = paths (services ++ lib.attrValues deployImages ++ [ dev ]) ++ batch;
  missing = lib.filterAttrs (_: drv: !(lib.elem drv.drvPath (covered ++ jobs))) packages;
  required = paths [
    packages.deploy
    packages.serviceClosures
    packages.runnerEntrypoint
  ];

  distinct = lib.assertMsg (lib.allUnique jobs) "ci.toml: two jobs build the same derivation";
  noRedundant = lib.assertMsg (
    lib.intersectLists covered jobs == [ ]
  ) "ci.toml: a job builds a package covered by another gate or reserved for batch publication";
  complete = lib.assertMsg (missing == { } && lib.subtractLists jobs required == [ ]) (
    "ci.toml: missing deploy, serviceClosures, runnerEntrypoint or package builds: "
    + lib.concatStringsSep ", " (lib.attrNames missing)
  );

  same =
    list: listed: expected:
    let
      missing = lib.subtractLists listed expected;
      unknown = lib.subtractLists expected listed;
    in
    lib.assertMsg (missing == [ ] && unknown == [ ]) (
      "ci.toml: ${list} misses [${lib.concatStringsSep ", " missing}]"
      + " and has the unknown [${lib.concatStringsSep ", " unknown}]"
    );

  mayFail = map (step: step.name) (lib.filter (step: step.allow_failure or false) ci.steps);
  noneMayFail = lib.assertMsg (mayFail == [ ]) (
    "ci.toml: the deploy would pass over a failure of [${lib.concatStringsSep ", " mayFail}]:"
    + " remove allow_failure"
  );

  maySkip = map (step: step.name) (lib.filter (step: step ? when) otherSteps);
  noneMaySkip = lib.assertMsg (maySkip == [ ]) (
    "ci.toml: garimpo skips the deploy when it skips one of [${lib.concatStringsSep ", " maySkip}]:"
    + " remove when"
  );

  pushToMain = {
    event = [ "push" ];
    branch = [ "main" ];
  };
  onlyOnMain = lib.assertMsg ((deploy.when or { }) == pushToMain) (
    "ci.toml: the deploy step's when must be a push to main and nothing else:"
    + " a status could run it after a failure, and paths could skip it"
  );

  offPushes = {
    event = [
      "schedule"
      "workflow_dispatch"
    ];
    branch = [ "main" ];
  };
  neverOnAPush = lib.assertMsg ((publish.when or { }) == offPushes) (
    "ci.toml: the publish-batch-images step's when must be a scheduled or manual run of main and"
    + " nothing else: on a push, each deploy would wait for it on the one deploy worker"
  );

  registryOnly = lib.assertMsg (
    lib.sort lib.lessThan (publish.secrets or [ ]) == [
      "GHCR_TOKEN"
      "GHCR_USERNAME"
    ]
  ) "ci.toml: the publish-batch-images step only pushes images: give it the GHCR secrets alone";

  defaultBranch = project.project.default_branch;
  scheduled =
    lib.assertMsg
      (lib.any (schedule: (schedule.branch or defaultBranch) == "main") (
        project.triggers.schedules or [ ]
      ))
      (
        "garimpo.toml: no [[triggers.schedules]] entry runs main,"
        + " so nothing would publish the fuzz and mutants images"
      );

  knownOutputs = lib.assertMsg (
    unknown == [ ]
  ) "ci.toml: unknown outputs: ${lib.concatStringsSep ", " unknown}";
  evaluatesDeploy = lib.assertMsg (lib.elem "packages.${system}.deploy" built) (
    "ci.toml: extra_outputs must include deploy" + " to check derivation coverage"
  );

  configuration =
    noneMayFail
    && noneMaySkip
    && onlyOnMain
    && neverOnAPush
    && registryOnly
    && scheduled
    && knownOutputs
    && evaluatesDeploy
    && same "the deploy step's needs" deploy.needs gates
    && same "the publish-batch-images step's needs" publish.needs gates;
in
{
  inherit configuration;
  valid = configuration && distinct && noRedundant && complete;
}
