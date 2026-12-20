{
  lib,
  ci,
  system,
  checks,
  packages,
}:
let
  deploy = lib.findSingle (
    step: step.name == "deploy"
  ) (throw "ci.toml has no deploy step") (throw "ci.toml has two deploy steps") ci.steps;
  otherSteps = lib.filter (step: step.name != "deploy") ci.steps;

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
in
noneMayFail
&& noneMaySkip
&& onlyOnMain
&& same "nix.extra_outputs" built packageOutputs
&& same "the deploy step's needs" deploy.needs gates
