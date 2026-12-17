{ lib }:
let
  matches = pattern: value: builtins.isString value && builtins.match pattern value != null;

  hasTraversalOrDupSlash =
    path:
    let
      segments = lib.splitString "/" path;
    in
    lib.hasInfix "//" path || builtins.elem ".." segments || builtins.elem "." segments;

  isUnderDir = dir: path: path == dir || lib.hasPrefix "${dir}/" path;

  isHttpUrl = matches "https?://[^[:space:]/][^[:space:]]*";

  isSafeIdentifier = matches "[A-Za-z0-9_][A-Za-z0-9._-]*";

  isSafeLabel = matches "[A-Za-z0-9_][A-Za-z0-9._:/=-]*";

  isUnixName = matches "[A-Za-z_][A-Za-z0-9_.-]*";

  isEnvVarName = matches "[A-Za-z_][A-Za-z0-9_]*";

  isLogLevel = matches "[^[:space:]]+";

  isSingleLineNonEmpty =
    value:
    builtins.isString value
    && !lib.hasInfix "\n" value
    && !lib.hasInfix "\r" value
    && builtins.match "[[:space:]]*" value == null;

  isBlank = value: builtins.isString value && builtins.match "[[:space:]]*" value != null;

  isCredName = matches "[a-z][a-z0-9-]*";

  isDiskPercent = value: builtins.isInt value && value >= 1 && value <= 99;

  isAbsoluteHostPath =
    path: matches "[^[:space:]%]+" path && lib.hasPrefix "/" path && !hasTraversalOrDupSlash path;

  isNonRootHostPath = path: isAbsoluteHostPath path && path != "/";

  isSecretPath = path: isNonRootHostPath path && !isUnderDir builtins.storeDir path;

  isDevicePath = path: isNonRootHostPath path && lib.hasPrefix "/dev/" path && path != "/dev/";

  isTimezone =
    value:
    matches "[A-Za-z0-9._+/-]+" value && !lib.hasPrefix "/" value && !hasTraversalOrDupSlash value;

  isSystemdUnit = matches "[A-Za-z0-9_][A-Za-z0-9@._:-]*";

  isTimeOfDay = matches "([01][0-9]|2[0-3]):[0-5][0-9]";

  timeToMinutes =
    value:
    assert lib.assertMsg (isTimeOfDay value) "timeToMinutes: expected HH:MM, got ${toString value}";
    let
      parts = builtins.match "([0-9]{2}):([0-9]{2})" value;
      hours = lib.toIntBase10 (builtins.elemAt parts 0);
      minutes = lib.toIntBase10 (builtins.elemAt parts 1);
    in
    hours * 60 + minutes;

  isSystemdSize = matches "(0|[1-9][0-9]{0,17}[KMGTPE]?|infinity)";

  parseSystemdSize =
    value:
    let
      parts = builtins.match "([0-9]+)([KMGTPE]?)" value;
      unitRanks = {
        "" = 0;
        K = 1;
        M = 2;
        G = 3;
        T = 4;
        P = 5;
        E = 6;
      };
    in
    assert lib.assertMsg (parts != null) "parseSystemdSize: invalid finite size ${toString value}";
    {
      num = lib.toIntBase10 (builtins.elemAt parts 0);
      rank = unitRanks.${builtins.elemAt parts 1};
    };

  divSteps =
    roundUp: steps: n:
    builtins.foldl' (acc: _: if roundUp then (acc + 1023) / 1024 else acc / 1024) n (
      builtins.genList (_: null) steps
    );

  systemdSizeLeq =
    a: b:
    assert lib.assertMsg (isSystemdSize a) "systemdSizeLeq: invalid size ${toString a}";
    assert lib.assertMsg (isSystemdSize b) "systemdSizeLeq: invalid size ${toString b}";
    if b == "infinity" then
      true
    else if a == "infinity" then
      false
    else
      let
        pa = parseSystemdSize a;
        pb = parseSystemdSize b;
      in
      if pa.rank == pb.rank then
        pa.num <= pb.num
      else if pa.rank < pb.rank then
        divSteps true (pb.rank - pa.rank) pa.num <= pb.num
      else
        pa.num <= divSteps false (pa.rank - pb.rank) pb.num;

  isCpuQuota = matches "[1-9][0-9]*%";

  escapeEre = lib.escape [
    "\\"
    "."
    "["
    "]"
    "^"
    "$"
    "("
    ")"
    "*"
    "+"
    "?"
    "{"
    "}"
    "|"
  ];

  presetValues = [
    "dedicated"
    "workstation"
  ];

  resolveWorkstationMode =
    preset: fallback:
    if preset == null then
      let
        fallbackIsBool = builtins.isBool fallback;
      in
      assert lib.assertMsg fallbackIsBool "resolveWorkstationMode: fallback must be a bool";
      fallback
    else if preset == "workstation" then
      true
    else if preset == "dedicated" then
      false
    else
      throw "resolveWorkstationMode: unsupported preset ${toString preset}";

  sharedOptions =
    {
      self,
      pkgs,
      defaultName,
    }:
    {
      enable = lib.mkEnableOption "garimpo-worker CI and fuzzing agent";

      preset = lib.mkOption {
        type = lib.types.nullOr (lib.types.enum presetValues);
        default = null;
        example = "dedicated";
        description = ''
          Role preset applying overridable lib.mkDefault values. "dedicated" is an
          always-on build and fuzz machine: no availability gate, maxConcurrency 2,
          and uncapped resource priority. "workstation" is a daily-driver desktop
          or laptop: low CPU and IO priority behind the availability gate with a
          root disk ceiling. null keeps every option at its plain default.
        '';
      };

      package = lib.mkOption {
        type = lib.types.package;
        default = self.packages.${pkgs.stdenv.hostPlatform.system}.garimpo-worker;
        defaultText = lib.literalExpression ''
          garimpo.packages.''${pkgs.stdenv.hostPlatform.system}.garimpo-worker
        '';
        description = "The garimpo-worker package to run.";
      };

      serverUrl = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "https://garimpo.tail174781.ts.net";
        description = "Base URL of the garimpo control-plane server.";
      };

      name = lib.mkOption {
        type = lib.types.str;
        default = defaultName;
        example = "nixos-offhours-1";
        description = "Worker / capacity unit name advertised to garimpo.";
      };

      labels = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        example = [
          "nix"
          "x86_64-linux"
          "offhours"
        ];
        description = "Capability labels advertised by this worker.";
      };

      tokenFile = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "/run/secrets/garimpo-worker-token";
        description = ''
          Absolute host path (outside /nix/store) to the worker credential or
          token file, such as a sops-nix or agenix secret path.
        '';
      };

      maxConcurrency = lib.mkOption {
        type = lib.types.ints.positive;
        default = 1;
        description = "Maximum number of concurrent jobs leased by this worker.";
      };

      timeoutStopSec = lib.mkOption {
        type = lib.types.ints.positive;
        default = 45;
        description = ''
          Grace period in seconds for draining active jobs on stop before
          forced termination.
        '';
      };

      logLevel = lib.mkOption {
        type = lib.types.str;
        default = "info";
        description = "RUST_LOG filter level for garimpo-worker.";
      };

      attic = {
        endpoint = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = null;
          example = "https://attic.tail174781.ts.net";
          description = "Optional Attic binary cache server endpoint URL.";
        };

        cache = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = null;
          example = "main";
          description = "Optional Attic cache name.";
        };

        tokenFile = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = null;
          example = "/run/secrets/attic-push-token";
          description = ''
            Absolute host path (outside /nix/store) to an Attic auth token file.
          '';
        };
      };

      extraArgs = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        description = "Extra CLI arguments appended to the garimpo-worker command.";
      };

      extraPackages = lib.mkOption {
        type = lib.types.listOf lib.types.package;
        default = [ ];
        description = "Extra packages added to the worker service PATH.";
      };

      environment = lib.mkOption {
        type = lib.types.attrsOf lib.types.str;
        default = { };
        description = "Additional environment variables passed to garimpo-worker.";
      };
    };

  sharedPresetConfig =
    cfg:
    assert lib.assertMsg (builtins.isAttrs cfg) "sharedPresetConfig: cfg must be an attrset";
    let
      isPreset =
        target:
        assert lib.assertMsg (
          cfg.preset == null || builtins.elem cfg.preset presetValues
        ) "sharedPresetConfig: unsupported preset ${toString cfg.preset}";
        cfg.preset == target;
    in
    lib.mkMerge [
      (lib.mkIf (isPreset "dedicated") {
        maxConcurrency = lib.mkDefault 2;
        availabilityGate.enable = lib.mkDefault false;
      })
      (lib.mkIf (isPreset "workstation") {
        maxConcurrency = lib.mkDefault 1;
        availabilityGate = {
          enable = lib.mkDefault true;
          maxRootDiskPercent = lib.mkDefault 85;
        };
      })
    ];

  sharedAssertions =
    cfg:
    let
      envNames = builtins.attrNames cfg.environment;
      reservedEnvNames = builtins.filter (
        name: name == "RUST_LOG" || lib.hasPrefix "GARIMPO_WORKER_" name
      ) envNames;
    in
    [
      {
        assertion = cfg.serverUrl != null && isHttpUrl cfg.serverUrl;
        message = ''
          services.garimpo-worker.serverUrl must be an http:// or https:// URL
          without whitespace.
        '';
      }
      {
        assertion = isSafeIdentifier cfg.name;
        message = ''
          services.garimpo-worker.name must start with [A-Za-z0-9_] and match
          [A-Za-z0-9_][A-Za-z0-9._-]*.
        '';
      }
      {
        assertion = lib.all isSafeLabel cfg.labels;
        message = ''
          services.garimpo-worker.labels entries must start with [A-Za-z0-9_]
          and match [A-Za-z0-9_][A-Za-z0-9._:/=-]*.
        '';
      }
      {
        assertion = isLogLevel cfg.logLevel;
        message = ''
          services.garimpo-worker.logLevel must be non-empty and contain no
          whitespace.
        '';
      }
      {
        assertion = lib.all isEnvVarName envNames;
        message = ''
          services.garimpo-worker.environment keys must be valid POSIX
          variable names matching [A-Za-z_][A-Za-z0-9_]*.
        '';
      }
      {
        assertion = reservedEnvNames == [ ];
        message = ''
          services.garimpo-worker.environment must not override module-managed
          variables (RUST_LOG or GARIMPO_WORKER_*): ${lib.concatStringsSep ", " reservedEnvNames}.
        '';
      }
      {
        assertion = cfg.tokenFile == null || isSecretPath cfg.tokenFile;
        message = ''
          services.garimpo-worker.tokenFile must be an absolute path outside
          /nix/store so secrets are never copied into the world-readable store.
        '';
      }
      {
        assertion = cfg.attic.endpoint == null || isHttpUrl cfg.attic.endpoint;
        message = ''
          services.garimpo-worker.attic.endpoint must be an http:// or https://
          URL without whitespace.
        '';
      }
      {
        assertion =
          let
            needsEndpoint = cfg.attic.cache != null || cfg.attic.tokenFile != null;
          in
          !needsEndpoint || cfg.attic.endpoint != null;
        message = ''
          services.garimpo-worker.attic.endpoint must be set when attic.cache or
          attic.tokenFile is configured.
        '';
      }
      {
        assertion = cfg.attic.cache == null || isSafeIdentifier cfg.attic.cache;
        message = ''
          services.garimpo-worker.attic.cache must start with [A-Za-z0-9_] and
          match [A-Za-z0-9_][A-Za-z0-9._-]*.
        '';
      }
      {
        assertion = cfg.attic.tokenFile == null || isSecretPath cfg.attic.tokenFile;
        message = ''
          services.garimpo-worker.attic.tokenFile must be an absolute path outside
          /nix/store so secrets are never copied into the world-readable store.
        '';
      }
    ];

  sharedGateOptions =
    {
      enableDescription,
      commandDescription ? ''
        Optional custom executable hook (exit 0 = available, non-zero = veto).
        When combined with built-in checks, runs after all built-in checks pass.
      '',
      maxRootDiskPercentDefault ? null,
      maxRootDiskPercentExample ? null,
      maxRootDiskPercentDescription ? "Maximum root filesystem usage percent before vetoing.",
      intervalSecondsDefault ? 5,
      intervalSecondsDefaultText ? null,
      hysteresisSecondsDefault ? 600,
    }:
    assert lib.assertMsg (isSingleLineNonEmpty enableDescription)
      "sharedGateOptions: enableDescription must be a non-empty single-line string";
    assert lib.assertMsg (
      maxRootDiskPercentDefault == null || isDiskPercent maxRootDiskPercentDefault
    ) "sharedGateOptions: maxRootDiskPercentDefault must be null or in 1..99";
    assert lib.assertMsg (
      maxRootDiskPercentExample == null || isDiskPercent maxRootDiskPercentExample
    ) "sharedGateOptions: maxRootDiskPercentExample must be null or in 1..99";
    assert lib.assertMsg (
      intervalSecondsDefaultText == null
      || builtins.isString intervalSecondsDefaultText
      || (builtins.isAttrs intervalSecondsDefaultText && intervalSecondsDefaultText ? _type)
    ) "sharedGateOptions: intervalSecondsDefaultText must be null, string, or literalExpression";
    assert lib.assertMsg (
      builtins.isInt hysteresisSecondsDefault && hysteresisSecondsDefault >= 0
    ) "sharedGateOptions: hysteresisSecondsDefault must be a non-negative integer";
    {
      enable = lib.mkEnableOption enableDescription;

      command = lib.mkOption {
        type = lib.types.nullOr (
          lib.types.either lib.types.package (lib.types.either lib.types.path lib.types.str)
        );
        default = null;
        description = commandDescription;
      };

      maxRootDiskPercent = lib.mkOption (
        {
          type = lib.types.nullOr (lib.types.ints.between 1 99);
          default = maxRootDiskPercentDefault;
          description = maxRootDiskPercentDescription;
        }
        // lib.optionalAttrs (maxRootDiskPercentExample != null) {
          example = maxRootDiskPercentExample;
        }
      );

      intervalSeconds = lib.mkOption (
        {
          type = lib.types.ints.positive;
          default =
            assert lib.assertMsg (
              builtins.isInt intervalSecondsDefault && intervalSecondsDefault > 0
            ) "sharedGateOptions: intervalSecondsDefault must be a positive integer";
            intervalSecondsDefault;
          description = "Polling interval in seconds for in-flight gate re-checks.";
        }
        // lib.optionalAttrs (intervalSecondsDefaultText != null) {
          defaultText = intervalSecondsDefaultText;
        }
      );

      hysteresisSeconds = lib.mkOption {
        type = lib.types.ints.unsigned;
        default = hysteresisSecondsDefault;
        description = "Cooldown seconds after a veto clears before resuming leases.";
      };
    };

  sharedGateAssertions =
    {
      gate,
      hasBuiltinGateChecks,
      customGateExecutable,
    }:
    assert lib.assertMsg (builtins.isBool gate.enable)
      "sharedGateAssertions: gate.enable must be a bool";
    assert lib.assertMsg (builtins.isBool hasBuiltinGateChecks)
      "sharedGateAssertions: hasBuiltinGateChecks must be a bool";
    assert lib.assertMsg (
      customGateExecutable == null || builtins.isString customGateExecutable
    ) "sharedGateAssertions: customGateExecutable must be null or a string";
    [
      {
        assertion = !gate.enable || hasBuiltinGateChecks || customGateExecutable != null;
        message = ''
          services.garimpo-worker.availabilityGate.enable requires either a
          custom command or at least one built-in gate check.
        '';
      }
      {
        assertion =
          let
            ok = customGateExecutable == null || isNonRootHostPath customGateExecutable;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.command must resolve to a
          non-root absolute path.
        '';
      }
    ];

  resolveCustomGateExecutable =
    command:
    let
      isPathOrString = builtins.isPath command || builtins.isString command;
      isSupported = command == null || lib.isDerivation command || isPathOrString;
      mainProgram = if lib.isDerivation command then command.meta.mainProgram or null else null;
      hasMainProgram = builtins.isString mainProgram && mainProgram != "";
      resolved =
        if command == null then
          null
        else if hasMainProgram then
          lib.getExe command
        else
          "${command}";
    in
    assert lib.assertMsg isSupported
      "resolveCustomGateExecutable: expected null, derivation, path, or string";
    assert lib.assertMsg (
      resolved == null || builtins.isString resolved
    ) "resolveCustomGateExecutable: resolved path must be null or string";
    resolved;

  resolveGatePath =
    {
      enable,
      hasBuiltinGateChecks,
      customGateExecutable,
      builtinGateScript,
    }:
    assert lib.assertMsg (builtins.isBool enable) "resolveGatePath: enable must be a bool";
    assert lib.assertMsg (builtins.isBool hasBuiltinGateChecks)
      "resolveGatePath: hasBuiltinGateChecks must be a bool";
    assert lib.assertMsg (
      customGateExecutable == null || builtins.isString customGateExecutable
    ) "resolveGatePath: customGateExecutable must be null or a string";
    if !enable then
      null
    else
      assert lib.assertMsg (
        hasBuiltinGateChecks || customGateExecutable != null
      ) "resolveGatePath: enabled gate requires built-in checks or a custom command";
      if hasBuiltinGateChecks then lib.getExe builtinGateScript else customGateExecutable;

  mkBuiltinGateScript =
    {
      pkgs,
      name,
      inhibitFile ? null,
      maxRootDiskPercent ? null,
      customGateExecutable ? null,
      extraRuntimeInputs ? [ ],
      checksBeforeDisk ? "",
      checksAfterDisk ? "",
    }:
    assert lib.assertMsg (isSafeIdentifier name)
      "mkBuiltinGateScript: invalid script name ${toString name}";
    assert lib.assertMsg (
      inhibitFile == null || isNonRootHostPath inhibitFile
    ) "mkBuiltinGateScript: inhibitFile must be null or a non-root absolute path";
    assert lib.assertMsg (
      maxRootDiskPercent == null || isDiskPercent maxRootDiskPercent
    ) "mkBuiltinGateScript: maxRootDiskPercent must be null or in 1..99";
    assert lib.assertMsg (
      customGateExecutable == null || isNonRootHostPath customGateExecutable
    ) "mkBuiltinGateScript: customGateExecutable must be null or a non-root absolute path";
    assert lib.assertMsg (builtins.isList extraRuntimeInputs)
      "mkBuiltinGateScript: extraRuntimeInputs must be a list";
    assert lib.assertMsg (builtins.isString checksBeforeDisk)
      "mkBuiltinGateScript: checksBeforeDisk must be a string";
    assert lib.assertMsg (builtins.isString checksAfterDisk)
      "mkBuiltinGateScript: checksAfterDisk must be a string";
    assert lib.assertMsg (
      inhibitFile != null
      || maxRootDiskPercent != null
      || customGateExecutable != null
      || !isBlank checksBeforeDisk
      || !isBlank checksAfterDisk
    ) "mkBuiltinGateScript: at least one gate check or custom executable is required";
    pkgs.writeShellApplication {
      inherit name;
      runtimeInputs = [
        pkgs.coreutils
        pkgs.gawk
        pkgs.gnugrep
      ]
      ++ extraRuntimeInputs;
      text = ''
        ${lib.optionalString (inhibitFile != null) ''
          if [ -e ${lib.escapeShellArg inhibitFile} ]; then
            exit 1
          fi
        ''}

        ${checksBeforeDisk}

        ${lib.optionalString (maxRootDiskPercent != null) ''
          disk_pct="$(df --output=pcent / | tail -n1 | tr -dc '0-9')"
          if [[ ! "$disk_pct" =~ ^[0-9]+$ ]] \
            || [ "$disk_pct" -ge ${toString maxRootDiskPercent} ]; then
            exit 1
          fi
        ''}

        ${checksAfterDisk}

        ${lib.optionalString (customGateExecutable != null) ''
          exec ${lib.escapeShellArg customGateExecutable}
        ''}

        exit 0
      '';
    };

  mkLauncherScript =
    {
      pkgs,
      name,
      cfg,
      gatePath,
      stateDir,
      tokenMode,
      runtimeInputs ? [ ],
      preLaunch ? "",
      preExec ? "",
      extraExports ? { },
    }:
    assert lib.assertMsg (isSafeIdentifier name)
      "mkLauncherScript: invalid script name ${toString name}";
    assert lib.assertMsg (builtins.elem tokenMode [
      "systemd-credentials"
      "direct-file"
    ]) "mkLauncherScript: unsupported tokenMode ${toString tokenMode}";
    let
      stateDirKeys = if builtins.isAttrs stateDir then builtins.attrNames stateDir else [ ];
      hasValidStateDirShape = stateDirKeys == [ "literal" ] || stateDirKeys == [ "shellVar" ];
      gate = cfg.availabilityGate;
      gateIntervalArg = lib.escapeShellArg (toString gate.intervalSeconds);
      gateHysteresisArg = lib.escapeShellArg (toString gate.hysteresisSeconds);

      stateDirShellExpr =
        if stateDir ? literal then
          lib.escapeShellArg stateDir.literal
        else
          "\"$" + stateDir.shellVar + "\"";

      formatExport = envName: value: "export ${envName}=${lib.escapeShellArg value}";
      extraExportLines = lib.concatStringsSep "\n" (lib.mapAttrsToList formatExport extraExports);

      mkTokenBlock =
        credName: filePath:
        assert lib.assertMsg (isCredName credName)
          "mkLauncherScript: invalid credential name ${toString credName}";
        assert lib.assertMsg (
          filePath == null || isSecretPath filePath
        ) "mkLauncherScript: ${credName} filePath must be null or a secret host path";
        let
          varName = "${lib.replaceStrings [ "-" ] [ "_" ] credName}_file";
          varRef = "$" + varName;
          envVar = "GARIMPO_WORKER_${lib.toUpper varName}";
          flag = "--${credName}-file";
          label = "${lib.replaceStrings [ "-" ] [ " " ] credName} file";
        in
        if filePath == null then
          ""
        else if tokenMode == "systemd-credentials" then
          ''
            if [ -z "''${CREDENTIALS_DIRECTORY:-}" ] \
              || [ ! -f "$CREDENTIALS_DIRECTORY/${credName}" ] \
              || [ ! -r "$CREDENTIALS_DIRECTORY/${credName}" ] \
              || [ ! -s "$CREDENTIALS_DIRECTORY/${credName}" ]; then
              echo "garimpo-worker: missing systemd ${credName} credential" >&2
              exit 1
            fi
            export ${envVar}="$CREDENTIALS_DIRECTORY/${credName}"
            args+=(${flag} "$CREDENTIALS_DIRECTORY/${credName}")
          ''
        else if tokenMode == "direct-file" then
          ''
            ${varName}=${lib.escapeShellArg filePath}
            if [ ! -f "${varRef}" ] || [ ! -r "${varRef}" ] || [ ! -s "${varRef}" ]; then
              echo "garimpo-worker: ${label} missing, empty, or unreadable: ${varRef}" >&2
              exit 1
            fi
            export ${envVar}="${varRef}"
            args+=(${flag} "${varRef}")
          ''
        else
          throw "mkLauncherScript: unsupported tokenMode ${toString tokenMode}";
    in
    assert lib.assertMsg hasValidStateDirShape
      "mkLauncherScript: stateDir must be either { literal = ...; } or { shellVar = ...; }";
    assert lib.assertMsg (
      !(stateDir ? literal) || isNonRootHostPath stateDir.literal
    ) "mkLauncherScript: stateDir.literal must be a non-root absolute path";
    assert lib.assertMsg (
      !(stateDir ? shellVar) || isEnvVarName stateDir.shellVar
    ) "mkLauncherScript: stateDir.shellVar must be a valid POSIX variable name";
    assert lib.assertMsg (
      cfg.serverUrl != null && isHttpUrl cfg.serverUrl
    ) "mkLauncherScript: cfg.serverUrl must be a valid http(s) URL";
    assert lib.assertMsg (
      gatePath == null || isNonRootHostPath gatePath
    ) "mkLauncherScript: gatePath must be null or a non-root absolute path";
    assert lib.assertMsg (builtins.isList runtimeInputs)
      "mkLauncherScript: runtimeInputs must be a list";
    assert lib.assertMsg (builtins.isString preLaunch)
      "mkLauncherScript: preLaunch must be a bash string";
    assert lib.assertMsg (builtins.isString preExec) "mkLauncherScript: preExec must be a string";
    assert lib.assertMsg (
      builtins.isAttrs extraExports
      && lib.all isEnvVarName (builtins.attrNames extraExports)
      && lib.all builtins.isString (builtins.attrValues extraExports)
    ) "mkLauncherScript: extraExports must map valid POSIX variable names to strings";
    pkgs.writeShellApplication {
      inherit name runtimeInputs;
      inheritPath = true;
      text = ''
        ${preLaunch}

        export GARIMPO_WORKER_SERVER_URL=${lib.escapeShellArg cfg.serverUrl}
        export GARIMPO_WORKER_NAME=${lib.escapeShellArg cfg.name}
        export GARIMPO_WORKER_STATE_DIR=${stateDirShellExpr}
        export GARIMPO_WORKER_MAX_CONCURRENCY=${lib.escapeShellArg (toString cfg.maxConcurrency)}

        ${extraExportLines}

        args=(
          run
          --server ${lib.escapeShellArg cfg.serverUrl}
          --name ${lib.escapeShellArg cfg.name}
          --state-dir ${stateDirShellExpr}
          --max-concurrency ${lib.escapeShellArg (toString cfg.maxConcurrency)}
        )

        ${lib.optionalString (cfg.labels != [ ]) ''
          export GARIMPO_WORKER_LABELS=${lib.escapeShellArg (lib.concatStringsSep "," cfg.labels)}
          ${lib.concatMapStringsSep "\n" (label: ''
            args+=(--label ${lib.escapeShellArg label})
          '') cfg.labels}
        ''}

        ${mkTokenBlock "token" cfg.tokenFile}

        ${lib.optionalString (cfg.attic.endpoint != null) ''
          export GARIMPO_WORKER_ATTIC_ENDPOINT=${lib.escapeShellArg cfg.attic.endpoint}
          args+=(--attic-endpoint ${lib.escapeShellArg cfg.attic.endpoint})
        ''}

        ${lib.optionalString (cfg.attic.cache != null) ''
          export GARIMPO_WORKER_ATTIC_CACHE=${lib.escapeShellArg cfg.attic.cache}
          args+=(--attic-cache ${lib.escapeShellArg cfg.attic.cache})
        ''}

        ${mkTokenBlock "attic-token" cfg.attic.tokenFile}

        ${lib.optionalString (gatePath != null) ''
          export GARIMPO_WORKER_GATE_CMD=${lib.escapeShellArg gatePath}
          export GARIMPO_WORKER_GATE_INTERVAL_SECS=${gateIntervalArg}
          export GARIMPO_WORKER_HYSTERESIS_SECS=${gateHysteresisArg}
          args+=(
            --gate-cmd ${lib.escapeShellArg gatePath}
            --gate-interval-secs ${gateIntervalArg}
            --hysteresis-secs ${gateHysteresisArg}
          )
        ''}

        ${lib.concatMapStringsSep "\n" (arg: ''
          args+=(${lib.escapeShellArg arg})
        '') cfg.extraArgs}

        ${preExec}

        exec ${lib.escapeShellArg (lib.getExe cfg.package)} "''${args[@]}"
      '';
    };
in
{
  inherit
    isUnderDir
    isHttpUrl
    isSafeIdentifier
    isSafeLabel
    isUnixName
    isEnvVarName
    isLogLevel
    isSingleLineNonEmpty
    isAbsoluteHostPath
    isNonRootHostPath
    isSecretPath
    isDevicePath
    isTimezone
    isSystemdUnit
    isTimeOfDay
    timeToMinutes
    isSystemdSize
    systemdSizeLeq
    isCpuQuota
    escapeEre
    sharedOptions
    sharedPresetConfig
    resolveWorkstationMode
    sharedAssertions
    sharedGateOptions
    sharedGateAssertions
    resolveCustomGateExecutable
    resolveGatePath
    mkBuiltinGateScript
    mkLauncherScript
    ;
}
