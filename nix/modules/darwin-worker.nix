{ self }:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.garimpo-worker;
  gate = cfg.availabilityGate;
  res = cfg.resources;
  workstationMode = cfg.mode == "agent" || gate.enable;

  common = import ./common.nix { inherit lib; };

  customGateExecutable =
    if gate.command == null then
      null
    else if lib.isDerivation gate.command && (gate.command.meta.mainProgram or null) != null then
      lib.getExe gate.command
    else
      toString gate.command;

  hasBuiltinGateChecks =
    gate.inhibitFile != null
    || gate.requireAcPower
    || gate.minIdleSeconds != null
    || gate.maxRootDiskPercent != null;

  builtinGateScript = pkgs.writeShellApplication {
    name = "garimpo-darwin-availability-gate";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.gawk
      pkgs.gnugrep
    ];
    text = ''
      ${lib.optionalString (gate.inhibitFile != null) ''
        if [ -e ${lib.escapeShellArg gate.inhibitFile} ]; then
          exit 1
        fi
      ''}

      ${lib.optionalString gate.requireAcPower ''
        pmset_bin=${lib.escapeShellArg gate.pmsetPath}
        if [ ! -x "$pmset_bin" ]; then
          exit 1
        fi
        batt="$("$pmset_bin" -g batt)" || exit 1
        if ! grep -qF -- "Now drawing from 'AC Power'" <<<"$batt"; then
          exit 1
        fi
      ''}

      ${lib.optionalString (gate.minIdleSeconds != null) ''
        ioreg_bin=${lib.escapeShellArg gate.ioregPath}
        if [ ! -x "$ioreg_bin" ]; then
          exit 1
        fi
        ioreg_out="$("$ioreg_bin" -c IOHIDSystem)" || exit 1
        idle_secs="$(awk '
          match($0, /"HIDIdleTime"[[:space:]]*=[[:space:]]*([0-9]+)[[:space:]]*$/, m) {
            print int(m[1] / 1000000000)
            exit
          }
        ' <<<"$ioreg_out")"
        if [[ ! "$idle_secs" =~ ^[0-9]+$ ]] \
          || [ "$idle_secs" -lt ${toString gate.minIdleSeconds} ]; then
          exit 1
        fi
      ''}

      ${lib.optionalString (gate.maxRootDiskPercent != null) ''
        disk_pct="$(df --output=pcent / | tail -n1 | tr -dc '0-9')"
        if [[ ! "$disk_pct" =~ ^[0-9]+$ ]] \
          || [ "$disk_pct" -ge ${toString gate.maxRootDiskPercent} ]; then
          exit 1
        fi
      ''}

      ${lib.optionalString (customGateExecutable != null) ''
        exec ${lib.escapeShellArg customGateExecutable}
      ''}

      exit 0
    '';
  };

  gatePath =
    if !gate.enable then
      null
    else if customGateExecutable != null && !hasBuiltinGateChecks then
      customGateExecutable
    else
      lib.getExe builtinGateScript;

  nixConfigLines =
    lib.optional (res.nixCores != null) "cores = ${toString res.nixCores}"
    ++ lib.optional (res.nixMaxJobs != null) "max-jobs = ${toString res.nixMaxJobs}";

  nixConfigValue = lib.concatStringsSep "\n" nixConfigLines;

  pathEntries =
    lib.optionals cfg.enableNix [
      (config.nix.package or pkgs.nix)
      pkgs.nix-eval-jobs
      pkgs.git
      pkgs.coreutils
    ]
    ++ lib.optional (cfg.attic.endpoint != null) pkgs.attic-client
    ++ cfg.extraPackages;

  packageBinPath = lib.makeBinPath pathEntries;

  servicePath = lib.concatStringsSep ":" (
    lib.optional (packageBinPath != "") packageBinPath
    ++ [
      "/run/current-system/sw/bin"
      "/nix/var/nix/profiles/default/bin"
      "/usr/bin"
      "/bin"
      "/usr/sbin"
      "/sbin"
    ]
  );

  daemonStateDir = if cfg.stateDir != null then cfg.stateDir else "/var/lib/garimpo-worker";
  daemonOwner =
    if cfg.user == null then
      ""
    else if cfg.group != null then
      "${cfg.user}:${cfg.group}"
    else
      cfg.user;

  gateIntervalArg = lib.escapeShellArg (toString gate.intervalSeconds);
  gateHysteresisArg = lib.escapeShellArg (toString gate.hysteresisSeconds);

  launcherScript = pkgs.writeShellApplication {
    name = "garimpo-worker-darwin-launch";
    runtimeInputs = [ pkgs.coreutils ];
    inheritPath = true;
    text = ''
      umask 077

      ${lib.optionalString (gatePath != null) ''
        if ! ${lib.escapeShellArg gatePath}; then
          exit 0
        fi
      ''}

      ${
        if cfg.stateDir != null then
          "state_dir=${lib.escapeShellArg cfg.stateDir}"
        else if cfg.mode == "daemon" then
          ''state_dir="/var/lib/garimpo-worker"''
        else
          ''
            if [ -z "''${HOME:-}" ]; then
              echo "garimpo-worker: HOME is unset in launchd agent mode" >&2
              exit 1
            fi
            state_dir="$HOME/Library/Application Support/garimpo-worker"
          ''
      }

      mkdir -p "$state_dir"
      chmod 700 "$state_dir"
      cd "$state_dir"

      export GARIMPO_WORKER_SERVER_URL=${lib.escapeShellArg cfg.serverUrl}
      export GARIMPO_WORKER_NAME=${lib.escapeShellArg cfg.name}
      export GARIMPO_WORKER_STATE_DIR="$state_dir"
      export GARIMPO_WORKER_MAX_CONCURRENCY=${lib.escapeShellArg (toString cfg.maxConcurrency)}

      ${lib.optionalString (res.nixCores != null) ''
        export GARIMPO_WORKER_NIX_CORES=${lib.escapeShellArg (toString res.nixCores)}
      ''}
      ${lib.optionalString (res.nixMaxJobs != null) ''
        export GARIMPO_WORKER_NIX_MAX_JOBS=${lib.escapeShellArg (toString res.nixMaxJobs)}
      ''}

      args=(
        run
        --server ${lib.escapeShellArg cfg.serverUrl}
        --name ${lib.escapeShellArg cfg.name}
        --state-dir "$state_dir"
        --max-concurrency ${lib.escapeShellArg (toString cfg.maxConcurrency)}
      )

      ${lib.optionalString (cfg.labels != [ ]) ''
        export GARIMPO_WORKER_LABELS=${lib.escapeShellArg (lib.concatStringsSep "," cfg.labels)}
        ${lib.concatMapStringsSep "\n" (label: ''
          args+=(--label ${lib.escapeShellArg label})
        '') cfg.labels}
      ''}

      ${lib.optionalString (cfg.tokenFile != null) ''
        token_file=${lib.escapeShellArg cfg.tokenFile}
        if [ ! -f "$token_file" ] || [ ! -r "$token_file" ] || [ ! -s "$token_file" ]; then
          echo "garimpo-worker: token file missing, empty, or unreadable: $token_file" >&2
          exit 1
        fi
        export GARIMPO_WORKER_TOKEN_FILE="$token_file"
        args+=(--token-file "$token_file")
      ''}

      ${lib.optionalString (cfg.attic.endpoint != null) ''
        export GARIMPO_WORKER_ATTIC_ENDPOINT=${lib.escapeShellArg cfg.attic.endpoint}
        args+=(--attic-endpoint ${lib.escapeShellArg cfg.attic.endpoint})
      ''}

      ${lib.optionalString (cfg.attic.cache != null) ''
        export GARIMPO_WORKER_ATTIC_CACHE=${lib.escapeShellArg cfg.attic.cache}
        args+=(--attic-cache ${lib.escapeShellArg cfg.attic.cache})
      ''}

      ${lib.optionalString (cfg.attic.tokenFile != null) ''
        attic_token_file=${lib.escapeShellArg cfg.attic.tokenFile}
        if [ ! -f "$attic_token_file" ] \
          || [ ! -r "$attic_token_file" ] \
          || [ ! -s "$attic_token_file" ]; then
          echo "garimpo-worker: attic token file missing, empty, or unreadable: $attic_token_file" \
            >&2
          exit 1
        fi
        export GARIMPO_WORKER_ATTIC_TOKEN_FILE="$attic_token_file"
        args+=(--attic-token-file "$attic_token_file")
      ''}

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

      exec ${lib.escapeShellArg (lib.getExe cfg.package)} "''${args[@]}"
    '';
  };

  launchdServiceConfig = {
    Label = cfg.label;
    ProgramArguments = [ (lib.getExe launcherScript) ];
    RunAtLoad = true;
    ProcessType = res.processType;
    Nice = res.nice;
    LowPriorityIO = res.lowPriorityIO;
    LowPriorityBackgroundIO = res.lowPriorityBackgroundIO;
    ExitTimeOut = cfg.timeoutStopSec;
    ThrottleInterval = 15;
    KeepAlive = if gate.enable then { SuccessfulExit = false; } else true;
    SoftResourceLimits = {
      NumberOfFiles = res.numberOfFiles;
    };
    HardResourceLimits = {
      NumberOfFiles = res.numberOfFiles;
    };
    EnvironmentVariables = {
      RUST_LOG = cfg.logLevel;
      PATH = servicePath;
    }
    // lib.optionalAttrs (nixConfigValue != "") {
      NIX_CONFIG = nixConfigValue;
    }
    // cfg.environment;
  }
  // lib.optionalAttrs gate.enable {
    StartInterval = gate.startInterval;
  }
  // lib.optionalAttrs (cfg.logFile != null) {
    StandardOutPath = cfg.logFile;
  }
  // lib.optionalAttrs (cfg.errorLogFile != null) {
    StandardErrorPath = cfg.errorLogFile;
  }
  // lib.optionalAttrs (cfg.mode == "daemon" && cfg.user != null) {
    UserName = cfg.user;
  }
  // lib.optionalAttrs (cfg.mode == "daemon" && cfg.group != null) {
    GroupName = cfg.group;
  };
in
{
  options.services.garimpo-worker =
    (common.sharedOptions {
      inherit self pkgs;
      defaultName = config.networking.hostName or "darwin-worker";
    })
    // {
      mode = lib.mkOption {
        type = lib.types.enum [
          "agent"
          "daemon"
        ];
        default = "agent";
        description = ''
          Whether to install as a per-user launchd agent (launchd.user.agents,
          recommended for personal MacBooks) or a system launchd daemon
          (launchd.daemons, recommended for headless Mac minis).
        '';
      };

      label = lib.mkOption {
        type = lib.types.str;
        default = "org.garimpo.worker";
        description = "launchd job Label written into the plist.";
      };

      user = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        description = ''
          Non-root macOS user name for daemon mode (required when mode = "daemon";
          must be null when mode = "agent").
        '';
      };

      group = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        description = ''
          Optional macOS group name for daemon mode (must be null when mode = "agent").
        '';
      };

      stateDir = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "/var/lib/garimpo-worker";
        description = ''
          Optional absolute state directory path. When null, agent mode uses
          "$HOME/Library/Application Support/garimpo-worker" and daemon mode uses
          "/var/lib/garimpo-worker".
        '';
      };

      logFile = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "/var/log/garimpo-worker.out.log";
        description = "Optional absolute path for launchd StandardOutPath.";
      };

      errorLogFile = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "/var/log/garimpo-worker.err.log";
        description = "Optional absolute path for launchd StandardErrorPath.";
      };

      enableNix = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Provide Nix and Git on the launchd job PATH.";
      };

      resources = {
        processType = lib.mkOption {
          type = lib.types.enum [
            "Background"
            "Standard"
            "Adaptive"
            "Interactive"
          ];
          default = if workstationMode then "Background" else "Standard";
          defaultText = lib.literalExpression ''
            if workstationMode then "Background" else "Standard"
          '';
          description = ''
            launchd ProcessType QoS class ("Standard" on dedicated daemons for
            Performance cores, "Background" on interactive/gated workstations).
          '';
        };

        nice = lib.mkOption {
          type = lib.types.ints.between (-20) 20;
          default = if workstationMode then 19 else 0;
          defaultText = lib.literalExpression "if workstationMode then 19 else 0";
          description = "launchd Nice priority value.";
        };

        lowPriorityIO = lib.mkOption {
          type = lib.types.bool;
          default = workstationMode;
          defaultText = lib.literalExpression "workstationMode";
          description = "Enable launchd LowPriorityIO throttling.";
        };

        lowPriorityBackgroundIO = lib.mkOption {
          type = lib.types.bool;
          default = workstationMode;
          defaultText = lib.literalExpression "workstationMode";
          description = "Enable launchd LowPriorityBackgroundIO throttling.";
        };

        numberOfFiles = lib.mkOption {
          type = lib.types.ints.positive;
          default = 65536;
          description = "Soft and hard open-file descriptor limit (NumberOfFiles).";
        };

        nixCores = lib.mkOption {
          type = lib.types.nullOr lib.types.ints.positive;
          default = if workstationMode then 4 else null;
          defaultText = lib.literalExpression "if workstationMode then 4 else null";
          description = ''
            Explicit Nix builder cores exported via NIX_CONFIG (required because
            macOS multi-user nix-daemon ignores client nice/ProcessType).
          '';
        };

        nixMaxJobs = lib.mkOption {
          type = lib.types.nullOr lib.types.ints.positive;
          default = if workstationMode then 1 else null;
          defaultText = lib.literalExpression "if workstationMode then 1 else null";
          description = "Explicit Nix max-jobs exported via NIX_CONFIG.";
        };
      };

      availabilityGate = {
        enable = lib.mkEnableOption "fail-closed local availability gate for macOS";

        command = lib.mkOption {
          type = lib.types.nullOr (
            lib.types.either lib.types.package (lib.types.either lib.types.path lib.types.str)
          );
          default = null;
          description = ''
            Optional custom executable hook (exit 0 = available, non-zero = veto).
          '';
        };

        inhibitFile = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default =
            let
              daemonInhibit = "/var/run/garimpo-worker/inhibit";
              agentInhibit = "/tmp/garimpo-worker.inhibit";
            in
            if cfg.mode == "daemon" then daemonInhibit else agentInhibit;
          defaultText = lib.literalExpression ''
            if config.services.garimpo-worker.mode == "daemon" then
              "/var/run/garimpo-worker/inhibit"
            else
              "/tmp/garimpo-worker.inhibit"
          '';
          description = ''
            Manual pause sentinel file checked by the built-in macOS gate.
            Defaults to /var/run/garimpo-worker/inhibit in daemon mode to avoid
            world-writable /tmp DoS, and /tmp/garimpo-worker.inhibit in agent mode.
          '';
        };

        requireAcPower = lib.mkOption {
          type = lib.types.bool;
          default = true;
          description = "Veto when running on battery power (pmset -g batt).";
        };

        pmsetPath = lib.mkOption {
          type = lib.types.str;
          default = "/usr/bin/pmset";
          description = "Absolute path to pmset used for AC-power detection.";
        };

        minIdleSeconds = lib.mkOption {
          type = lib.types.nullOr lib.types.ints.positive;
          default = 600;
          description = ''
            Minimum HID user idle time in seconds (ioreg IOHIDSystem) before
            allowing jobs. Set to null on headless Macs.
          '';
        };

        ioregPath = lib.mkOption {
          type = lib.types.str;
          default = "/usr/sbin/ioreg";
          description = "Absolute path to ioreg used for HID idle detection.";
        };

        maxRootDiskPercent = lib.mkOption {
          type = lib.types.nullOr (lib.types.ints.between 1 99);
          default = 85;
          description = "Maximum root volume usage percent before vetoing.";
        };

        intervalSeconds = lib.mkOption {
          type = lib.types.ints.positive;
          default = 15;
          description = "Polling interval in seconds for in-flight gate re-checks.";
        };

        hysteresisSeconds = lib.mkOption {
          type = lib.types.ints.unsigned;
          default = 600;
          description = "Cooldown seconds after a veto clears before resuming leases.";
        };

        startInterval = lib.mkOption {
          type = lib.types.ints.positive;
          default = 300;
          description = ''
            launchd StartInterval (seconds) between re-checks when a gated
            startup exits cleanly.
          '';
        };
      };
    };

  config = lib.mkIf cfg.enable {
    assertions = (common.sharedAssertions cfg) ++ [
      {
        assertion = common.isSafeIdentifier cfg.label;
        message = ''
          services.garimpo-worker.label must start with [A-Za-z0-9_] and match
          [A-Za-z0-9_][A-Za-z0-9._-]*.
        '';
      }
      {
        assertion = !(cfg.environment ? PATH);
        message = ''
          services.garimpo-worker.environment must not override PATH; use
          services.garimpo-worker.extraPackages instead.
        '';
      }
      {
        assertion = !(nixConfigValue != "" && cfg.environment ? NIX_CONFIG);
        message = ''
          services.garimpo-worker.environment must not override NIX_CONFIG when
          resources.nixCores or resources.nixMaxJobs is set.
        '';
      }
      {
        assertion =
          let
            validDaemonUser = cfg.user != null && common.isUnixName cfg.user && cfg.user != "root";
          in
          cfg.mode != "daemon" || validDaemonUser;
        message = ''
          services.garimpo-worker.user must be set to a valid non-root macOS
          user name when mode = "daemon".
        '';
      }
      {
        assertion =
          let
            grp = cfg.group;
            nonAdmin = grp != "root" && grp != "wheel";
            validDaemonGroup = grp == null || (common.isUnixName grp && nonAdmin);
          in
          cfg.mode != "daemon" || validDaemonGroup;
        message = ''
          services.garimpo-worker.group must be null or a valid non-root/non-wheel
          macOS group name when mode = "daemon".
        '';
      }
      {
        assertion = cfg.mode != "agent" || (cfg.user == null && cfg.group == null);
        message = ''
          services.garimpo-worker.user and group must be null when
          mode = "agent" (launchd forbids UserName/GroupName in LaunchAgents).
        '';
      }
      {
        assertion = cfg.stateDir == null || common.isSecretPath cfg.stateDir;
        message = ''
          services.garimpo-worker.stateDir must be a non-root absolute host path
          outside /nix/store.
        '';
      }
      {
        assertion = cfg.logFile == null || common.isSecretPath cfg.logFile;
        message = ''
          services.garimpo-worker.logFile must be a non-root absolute host path
          outside /nix/store.
        '';
      }
      {
        assertion = cfg.errorLogFile == null || common.isSecretPath cfg.errorLogFile;
        message = ''
          services.garimpo-worker.errorLogFile must be a non-root absolute host
          path outside /nix/store.
        '';
      }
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
            ok = customGateExecutable == null || common.isNonRootHostPath customGateExecutable;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.command must resolve to a
          non-root absolute path.
        '';
      }
      {
        assertion =
          let
            ok = gate.inhibitFile == null || common.isNonRootHostPath gate.inhibitFile;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.inhibitFile must be a
          non-root absolute path.
        '';
      }
      {
        assertion =
          let
            ok = !gate.requireAcPower || common.isNonRootHostPath gate.pmsetPath;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.pmsetPath must be a non-root
          absolute path.
        '';
      }
      {
        assertion =
          let
            ok = gate.minIdleSeconds == null || common.isNonRootHostPath gate.ioregPath;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.ioregPath must be a non-root
          absolute path.
        '';
      }
    ];

    system.activationScripts.postActivation.text =
      lib.mkIf (cfg.mode == "daemon" && cfg.user != null)
        ''
          mkdir -p ${lib.escapeShellArg daemonStateDir}
          chown ${lib.escapeShellArg daemonOwner} ${lib.escapeShellArg daemonStateDir}
          chmod 0700 ${lib.escapeShellArg daemonStateDir}
        '';

    launchd.user.agents = lib.mkIf (cfg.mode == "agent") {
      garimpo-worker = {
        serviceConfig = launchdServiceConfig;
      };
    };

    launchd.daemons = lib.mkIf (cfg.mode == "daemon") {
      garimpo-worker = {
        serviceConfig = launchdServiceConfig;
      };
    };
  };
}
