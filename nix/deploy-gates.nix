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
  templates = ci.templates or { };
  extendsList =
    layer:
    if !(layer ? extends) then
      [ ]
    else if builtins.isString layer.extends then
      [ layer.extends ]
    else
      layer.extends;
  mergeListField =
    field: base: layer:
    if !(layer ? ${field}) then
      lib.optionalAttrs (base ? ${field}) { ${field} = base.${field}; }
    else if layer.${field} == [ ] then
      { ${field} = [ ]; }
    else
      { ${field} = lib.unique ((base.${field} or [ ]) ++ layer.${field}); };
  mergeLayer =
    base: layer:
    (base // builtins.removeAttrs layer [ "extends" ])
    // (mergeListField "needs" base layer)
    // (mergeListField "labels" base layer)
    // (mergeListField "secrets" base layer)
    // lib.optionalAttrs (base ? when || layer ? when) {
      when = (base.when or { }) // (layer.when or { });
    }
    // lib.optionalAttrs (base ? env || layer ? env) {
      env = (base.env or { }) // (layer.env or { });
    };
  resolveTemplate =
    name:
    let
      raw = templates.${name} or (throw "ci.toml extends unknown template ${name}");
      parents = lib.foldl' (acc: parent: mergeLayer acc (resolveTemplate parent)) { } (
        extendsList raw
      );
    in
    mergeLayer parents raw;
  resolveStep =
    step:
    let
      withDefaults = mergeLayer (ci.defaults or { }) { };
      withTemplates = lib.foldl' (acc: name: mergeLayer acc (resolveTemplate name)) withDefaults (
        extendsList step
      );
    in
    mergeLayer withTemplates step;
  steps = map resolveStep ci.steps;

  stepNamed =
    name:
    lib.findSingle (
      step: step.name == name
    ) (throw "ci.toml has no ${name} step") (throw "ci.toml has two ${name} steps") steps;
  deploy = stepNamed "deploy";
  publish = stepNamed "publish-batch-images";
  otherSteps = lib.filter (step: step.name != deploy.name && step.name != publish.name) steps;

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

  mayFail = map (step: step.name) (lib.filter (step: step.allow_failure or false) steps);
  noneMayFail = lib.assertMsg (mayFail == [ ]) (
    "ci.toml: the deploy would pass over a failure of [${lib.concatStringsSep ", " mayFail}]:"
    + " remove allow_failure"
  );

  maySkip = map (step: step.name) (lib.filter (step: step ? when) otherSteps);
  noneMaySkip = lib.assertMsg (maySkip == [ ]) (
    "ci.toml: garimpo skips the deploy when it skips one of [${lib.concatStringsSep ", " maySkip}]:"
    + " remove when"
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
  stepSetsCores = step: commandSetsCores (stepCommand step);
  setsCores = map (step: step.name) (lib.filter stepSetsCores steps);
  noCores = lib.assertMsg (setsCores == [ ]) (
    "ci.toml: [${lib.concatStringsSep ", " setsCores}] sets --cores:"
    + " leave build parallelism to the worker's /etc/nix/nix.conf"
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
    && noCores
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
