{
  lib,
  ci,
  project,
  system,
  checks,
  packages,
  services,
  serverBuilds,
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
  offPushEvents = [
    "schedule"
    "workflow_dispatch"
  ];
  onChangedPaths = {
    event = [ "pull_request" ] ++ offPushEvents;
  };
  neverOnPush =
    step:
    let
      condition = step.when or { };
    in
    condition == {
      event = offPushEvents;
    }
    || condition ? paths && removeAttrs condition [ "paths" ] == onChangedPaths;
  offPush = lib.partition neverOnPush otherSteps;
  offPushSteps = map (step: step.name) offPush.right;
  gateSteps = offPush.wrong;

  outputs = lib.mapAttrs' (name: lib.nameValuePair "packages.${system}.${name}") packages;
  built = map (lib.replaceStrings [ "{system}" ] [ system ]) ci.nix.extra_outputs;
  gates = lib.attrNames checks ++ built ++ map (step: step.name) gateSteps;
  paths = map (drv: drv.drvPath);
  jobs = paths (lib.attrValues checks ++ map (name: outputs.${name}) built);
  unknown = lib.subtractLists (lib.attrNames outputs) built;
  batch = paths (
    [ packages.publishBatchImages ]
    ++ packages.publishBatchImages.batchChecks
    ++ lib.attrValues batchImages
  );
  server = lib.attrValues serverBuilds;
  images = lib.attrValues deployImages;
  covered = paths (services ++ server ++ images ++ [ dev ]) ++ batch;
  missing = lib.filterAttrs (_: drv: !(lib.elem drv.drvPath (covered ++ jobs))) packages;

  distinct = lib.assertMsg (lib.allUnique jobs) "ci.toml: two jobs build the same derivation";
  noRedundant = lib.assertMsg (
    lib.intersectLists covered jobs == [ ]
  ) "ci.toml: a job builds a package covered by another gate or reserved for batch publication";
  complete = lib.assertMsg (
    missing == { }
  ) "ci.toml: no job builds [${lib.concatStringsSep ", " (lib.attrNames missing)}]";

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

  maySkip = map (step: step.name) (lib.filter (step: step ? when) gateSteps);
  noneMaySkip = lib.assertMsg (maySkip == [ ]) (
    "ci.toml: garimpo skips the deploy when it skips one of [${lib.concatStringsSep ", " maySkip}]:"
    + " remove when, or make it exactly the events schedule and workflow_dispatch, or exactly the"
    + " events pull_request, schedule and workflow_dispatch with paths"
  );

  needOffPush = map (step: step.name) (
    lib.filter (step: lib.intersectLists offPushSteps (step.needs or [ ]) != [ ]) gateSteps
  );
  noneNeedOffPush = lib.assertMsg (needOffPush == [ ]) (
    "ci.toml: a push never runs [${lib.concatStringsSep ", " offPushSteps}], so garimpo would skip"
    + " [${lib.concatStringsSep ", " needOffPush}] and the deploy with them: remove them from needs"
  );

  endsNixFlags = arg: arg == "--" || arg == "--command" || arg == "-c";
  nixArgs =
    args:
    if args == [ ] then
      [ ]
    else
      let
        prog = baseNameOf (builtins.head args);
        rest = builtins.tail args;
        stop = lib.lists.findFirstIndex endsNixFlags null rest;
      in
      if prog == "nix" || lib.hasPrefix "nix-" prog then
        if stop == null then rest else lib.take stop rest
      else
        [ ];
  argvSetsCores =
    args:
    let
      flags = nixArgs args;
      pairs = lib.zipLists flags (lib.drop 1 flags);
    in
    lib.any (arg: arg == "--cores" || lib.hasPrefix "--cores=" arg) flags
    || lib.any (pair: pair.fst == "--option" && pair.snd == "cores") pairs;
  coresPattern =
    "(.*[[:space:]])?(--cores([=[:space:]]|$)" + "|--option[[:space:]]+cores([[:space:]]|$)).*";
  shellSetsCores = command: builtins.match coresPattern command != null;
  shellCommand = shell: if builtins.isAttrs shell then shell.command or [ ] else shell;
  stepCommand = step: step.command or (shellCommand (step.nix_shell or [ ]));
  commandSetsCores =
    command:
    if builtins.isList command then
      argvSetsCores command
    else if builtins.isString command then
      shellSetsCores command
    else
      false;
  prepareCommand = step: step.env.GARIMPO_PREPARE or "";
  stepSetsCores = step: commandSetsCores (stepCommand step) || shellSetsCores (prepareCommand step);
  setsCores = map (step: step.name) (lib.filter stepSetsCores ci.steps);
  noCores = lib.assertMsg (setsCores == [ ]) (
    "ci.toml: [${lib.concatStringsSep ", " setsCores}] sets --cores:"
    + " leave build parallelism to the worker's /etc/nix/nix.conf"
  );

  startsWithNix = step: !(step ? command) || lib.head (lib.toList step.command) == "nix";
  startWithoutNix = map (step: step.name) (lib.filter (step: !(startsWithNix step)) otherSteps);
  allStartWithNix = lib.assertMsg (startWithoutNix == [ ]) (
    "ci.toml: [${lib.concatStringsSep ", " startWithoutNix}] can't start on every worker:"
    + " the desktop's has no bash in its PATH, so make the command a list that starts with nix,"
    + " such as nix develop . --command"
  );

  evaluateFirst = mode: output: [
    "bash"
    "scripts/evaluate-first.sh"
    mode
    ".#${output}"
  ];
  freesTheEvaluator =
    lib.assertMsg
      (
        prepareCommand deploy == lib.concatStringsSep " " (evaluateFirst "build" "deploy")
        && stepCommand deploy == evaluateFirst "run" "deploy"
        && stepCommand publish == evaluateFirst "run" "publishBatchImages"
      )
      (
        "ci.toml: the deploy step must run bash scripts/evaluate-first.sh run .#deploy, its"
        + " GARIMPO_PREPARE the same with build, and publish-batch-images the same with run"
        + " .#publishBatchImages: nix run and nix build .#deploy keep the evaluator's 3 GiB until"
        + " the build ends, and garimpo ignores a prepare command that fails"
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
    event = offPushEvents;
    branch = [ "main" ];
  };
  neverOnAPush = lib.assertMsg ((publish.when or { }) == offPushes) (
    "ci.toml: the publish-batch-images step's when must be a scheduled or manual run of main and"
    + " nothing else: on a push, each deploy would wait for it on the one deploy worker"
  );

  conditions = ci.nix.when or { };
  admits = listed: needed: listed == [ ] || lib.subtractLists listed needed == [ ];
  runsOffPushes =
    condition:
    admits (condition.event or [ ]) offPushes.event
    && admits (condition.branch or [ ]) offPushes.branch;
  skippedOffPushes = lib.attrNames (
    lib.filterAttrs (_: condition: !(runsOffPushes condition)) conditions
  );
  noneSkippedOffPushes = lib.assertMsg (skippedOffPushes == [ ]) (
    "ci.toml: garimpo skips publish-batch-images when it skips one of"
    + " [${lib.concatStringsSep ", " skippedOffPushes}]:"
    + " let nix.when run them on main for the events schedule and workflow_dispatch"
  );

  jobOutputs = map (name: "checks.${system}.${name}") (lib.attrNames checks) ++ built;
  outputsNamed =
    name:
    let
      expanded = lib.replaceStrings [ "{system}" ] [ system ] name;
    in
    lib.intersectLists jobOutputs [
      expanded
      "checks.${system}.${expanded}"
      "packages.${system}.${expanded}"
    ];
  conditional = lib.concatMap outputsNamed (lib.attrNames conditions);
  noJob = lib.filter (name: outputsNamed name == [ ]) (lib.attrNames conditions);
  conditionsNameJobs = lib.assertMsg (noJob == [ ]) (
    "ci.toml: nix.when names [${lib.concatStringsSep ", " noJob}],"
    + " which is no flake check and no extra output"
  );

  needsConditional =
    step: lib.intersectLists conditional (lib.concatMap outputsNamed (step.needs or [ ])) != [ ];
  needConditional = map (step: step.name) (
    lib.filter needsConditional (gateSteps ++ lib.filter (step: step.when ? paths) offPush.right)
  );
  noneNeedConditional = lib.assertMsg (needConditional == [ ]) (
    "ci.toml: [${lib.concatStringsSep ", " needConditional}] needs a check that nix.when can skip"
    + " on a pull request, and garimpo would skip the step with it: remove it from needs"
  );

  pathOf = file: lib.removePrefix "${toString ../.}/" (toString file);
  files = map pathOf (lib.fileset.toList ../.);
  regexOf =
    pattern:
    lib.replaceStrings [ "\\*\\*/" "\\*\\*" "\\*" "\\?" ] [ "(.*/)?" ".*" "[^/]*" "[^/]" ] (
      lib.escapeRegex (lib.removePrefix "!" pattern)
    );
  matchesNoFile =
    pattern:
    let
      regex = regexOf pattern;
    in
    !lib.any (file: builtins.match regex file != null) files;
  patterns = lib.concatMap (condition: condition.paths or [ ]) (
    lib.attrValues conditions ++ map (step: step.when or { }) ci.steps
  );
  stale = lib.filter matchesNoFile (lib.unique patterns);
  patternsMatchFiles = lib.assertMsg (
    stale == [ ]
  ) "ci.toml: a when has paths that match no file: [${lib.concatStringsSep ", " stale}]";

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

  configuration =
    noneMayFail
    && noneMaySkip
    && noneNeedOffPush
    && noCores
    && allStartWithNix
    && freesTheEvaluator
    && onlyOnMain
    && neverOnAPush
    && noneSkippedOffPushes
    && conditionsNameJobs
    && noneNeedConditional
    && registryOnly
    && scheduled
    && knownOutputs
    && same "the deploy step's needs" deploy.needs gates
    && same "the publish-batch-images step's needs" publish.needs gates;
in
{
  inherit configuration;
  valid = configuration && patternsMatchFiles && distinct && noRedundant && complete;
}
