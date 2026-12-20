{
  lib,
  ci,
  project,
  system,
  checks,
  packages,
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

  packageOutputs = map (name: "packages.${system}.${name}") (lib.attrNames packages);
  built = map (lib.replaceStrings [ "{system}" ] [ system ]) ci.nix.extra_outputs;
  gates = lib.attrNames checks ++ packageOutputs ++ map (step: step.name) otherSteps;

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
in
noneMayFail
&& noneMaySkip
&& onlyOnMain
&& neverOnAPush
&& registryOnly
&& scheduled
&& same "nix.extra_outputs" built packageOutputs
&& same "the deploy step's needs" deploy.needs gates
&& same "the publish-batch-images step's needs" publish.needs gates
