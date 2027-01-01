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
  common = import ./common.nix { inherit lib; };
  workstationMode = common.resolveWorkstationMode cfg.preset (cfg.mode == "agent" || gate.enable);

  budgeted = common.isBudgeted cfg;
  nixDaemon = cfg.nixDaemon.enable;
  nixDaemonSocket = "/var/run/garimpo-nix-daemon/socket";
  nixPackage = config.nix.package or pkgs.nix;
  pauseDir = "/var/db/garimpo-worker";
  pauseFileExpr =
    if cfg.mode == "daemon" then
      lib.escapeShellArg "${pauseDir}/pause"
    else if cfg.stateDir != null then
      lib.escapeShellArg "${cfg.stateDir}/pause"
    else
      ''"$HOME/Library/Application Support/garimpo-worker/pause"'';

  nixDaemonScript = pkgs.writeShellApplication {
    name = "garimpo-nix-daemon";
    runtimeInputs = [ pkgs.coreutils ];
    text = ''
      mkdir -p ${lib.escapeShellArg (builtins.dirOf nixDaemonSocket)}
      export NIX_DAEMON_SOCKET_PATH=${lib.escapeShellArg nixDaemonSocket}
      exec ${lib.escapeShellArg "${nixPackage}/bin/nix-daemon"}
    '';
  };

  launchdDomain = if cfg.mode == "daemon" then "system" else "gui/$(id -u)";
  launchdTarget = "${launchdDomain}/${cfg.label}";
  usesCaffeinate = cfg.alwaysOn || cfg.caffeinatePerJob;

  ctlScript = common.mkCtlScript {
    inherit pkgs pauseFileExpr;
    inherit (gate) inhibitFile;
    gatePath = if gate.enable then gatePath else null;
    startIfStopped = ''
      if ! /bin/launchctl kickstart "${launchdTarget}"; then
        echo "could not start ${launchdTarget}; if it is stopped, start it as root" >&2
      fi
    '';
    showService = ''
      /bin/launchctl print "${launchdTarget}" || true
    '';
  };

  customGateExecutable = common.resolveCustomGateExecutable gate.command;

  hasBuiltinGateChecks =
    gate.inhibitFile != null
    || gate.requireAcPower
    || gate.requireFullWake
    || gate.minIdleSeconds != null
    || gate.maxRootDiskPercent != null;

  builtinGateScript = common.mkBuiltinGateScript {
    inherit pkgs customGateExecutable;
    inherit (gate) inhibitFile maxRootDiskPercent leaseMaxRootDiskPercent;
    name = "garimpo-darwin-availability-gate";
    checksBeforeDisk = ''
      power_probe() {
        local LC_ALL=C output
        output="$(timeout --kill-after=1 5 "$@" 2>/dev/null | head -c 1048577)" || return 1
        if (( ''${#output} > 1048576 )); then
          return 1
        fi
        printf '%s\n' "$output"
      }

      ${lib.optionalString gate.requireAcPower ''
        pmset_bin=${lib.escapeShellArg gate.pmsetPath}
        if [ ! -x "$pmset_bin" ]; then
          veto power "AC power status unavailable"
        fi
        batt="$(power_probe "$pmset_bin" -g batt)" || veto power "AC power status unavailable"
        if [ "$(head -n 1 <<<"$batt")" != "Now drawing from 'AC Power'" ]; then
          veto power "on battery power"
        fi
      ''}

      ${lib.optionalString gate.requireFullWake ''
        if [ "''${GARIMPO_GATE_MODE:-lease}" != running ]; then
          ioreg_bin=${lib.escapeShellArg gate.ioregPath}
          if [ ! -x "$ioreg_bin" ]; then
            veto power "macOS power state unavailable"
          fi
          power_state="$(
            power_probe "$ioreg_bin" -r -c IOPMrootDomain -d 1 -w 0 |
              LC_ALL=C awk '
                function number(value) {
                  if (value !~ /^[0-9]{1,10}$/ || value + 0 > 4294967295) invalid = 1
                  return value + 0
                }
                NR == 1 {
                  if ($1 != "+-o" || $2 != "IOPMrootDomain") invalid = 1
                  next
                }
                /^[ |\t]*\+-o / { invalid = 1 }
                /^[ |\t]*"System Capabilities"[ \t]*=/ {
                  sub(/^[^=]*=[ \t]*/, "")
                  sub(/[ \t]*$/, "")
                  system_count++
                  capabilities = number($0)
                }
                /^[ |\t]*"IOPowerManagement"[ \t]*=/ {
                  power_count++
                  if (!sub(/^[^=]*=[ \t]*\{/, "") || !sub(/\}[ \t]*$/, "")) invalid = 1
                  count = split($0, fields, ",")
                  for (i = 1; i <= count; i++) {
                    if (!match(fields[i], /^[ \t]*"([^"]+)"[ \t]*=[ \t]*(.*)$/, pair)) {
                      invalid = 1
                      break
                    }
                    key = pair[1]
                    sub(/[ \t]*$/, "", pair[2])
                    if (key == "DesiredPowerState" || key == "MachineState") invalid = 1
                    if (key ~ /^(CurrentPowerState|MaxPowerState|CapabilityFlags)$/) {
                      if (key in power) invalid = 1
                      power[key] = number(pair[2])
                    }
                  }
                }
                END {
                  if (invalid || power_count != 1 || length(power) != 3) {
                    print "unknown"
                    exit
                  }
                  current = power["CurrentPowerState"]
                  if (current == 3) print "dark_wake"
                  else if (current < 3) print "sleeping"
                  else if (current != 4 || power["MaxPowerState"] != 4 || system_count != 1)
                    print "unknown"
                  else if (!and(power["CapabilityFlags"], 2)) print "unknown"
                  else if (!and(capabilities, 1)) print "sleeping"
                  else if (!and(capabilities, 2)) print "dark_wake"
                  else print "full_wake"
                }
              '
          )" || power_state="unknown"
          case "$power_state" in
            full_wake) ;;
            dark_wake) veto power "macOS host is sleeping (Dark Wake)" ;;
            sleeping) veto power "macOS host is sleeping or transitioning to sleep" ;;
            *) veto power "macOS power state unavailable" ;;
          esac
        fi
      ''}

      ${lib.optionalString (gate.minIdleSeconds != null) ''
        ioreg_bin=${lib.escapeShellArg gate.ioregPath}
        if [ ! -x "$ioreg_bin" ]; then
          veto idle "user idle time unavailable"
        fi
        ioreg_out="$(power_probe "$ioreg_bin" -r -c IOHIDSystem -d 1 -w 0)" \
          || veto idle "user idle time unavailable"
        idle_secs="$(awk '
          match($0, /"HIDIdleTime"[[:space:]]*=[[:space:]]*([0-9]+)[[:space:]]*$/, m) {
            print int(m[1] / 1000000000)
            exit
          }
        ' <<<"$ioreg_out")" || idle_secs=""
        if [[ ! "$idle_secs" =~ ^[0-9]+$ ]]; then
          veto idle "user idle time unavailable"
        fi
        if [ "$idle_secs" -lt ${toString gate.minIdleSeconds} ]; then
          idle_msg="user active (idle ''${idle_secs}s,"
          idle_msg="$idle_msg minimum ${toString gate.minIdleSeconds}s)"
          veto idle "$idle_msg"
        fi
      ''}
    '';
  };

  gatePath = common.resolveGatePath {
    inherit (gate) enable;
    inherit hasBuiltinGateChecks customGateExecutable builtinGateScript;
  };

  nixConfigLines =
    lib.optional (res.nixCores != null) "cores = ${toString res.nixCores}"
    ++ lib.optional (res.nixMaxJobs != null) "max-jobs = ${toString res.nixMaxJobs}";

  nixConfigValue = lib.concatStringsSep "\n" nixConfigLines;

  pathEntries =
    lib.optionals cfg.enableNix [
      nixPackage
      pkgs.nix-eval-jobs
      pkgs.git
      pkgs.coreutils
    ]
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

  launcherScript = common.mkLauncherScript {
    inherit pkgs cfg gatePath;
    name = "garimpo-worker-darwin-launch";
    runtimeInputs = [ pkgs.coreutils ];
    stateDir = {
      shellVar = "state_dir";
    };
    tokenMode = "direct-file";
    preLaunch = ''
      umask 077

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
    '';
    preExec = lib.optionalString cfg.alwaysOn ''
      caffeinate_bin=${lib.escapeShellArg cfg.caffeinatePath}
      if [ ! -f "$caffeinate_bin" ] || [ ! -x "$caffeinate_bin" ]; then
        echo "garimpo-worker: caffeinate is not an executable file: $caffeinate_bin" >&2
        exit 1
      fi
      "$caffeinate_bin" -s -i -w "$$" </dev/null >/dev/null &
    '';
    inherit pauseFileExpr;
    extraWorkerArgs =
      lib.optionals (res.nixCores != null) [
        "--nix-cores"
        (toString res.nixCores)
      ]
      ++ lib.optionals (res.nixMaxJobs != null) [
        "--nix-max-jobs"
        (toString res.nixMaxJobs)
      ]
      ++ lib.optionals cfg.caffeinatePerJob [
        "--caffeinate-per-job"
        cfg.caffeinatePath
      ];
    extraExports =
      lib.optionalAttrs (res.nixCores != null) {
        GARIMPO_WORKER_NIX_CORES = toString res.nixCores;
      }
      // lib.optionalAttrs (res.nixMaxJobs != null) {
        GARIMPO_WORKER_NIX_MAX_JOBS = toString res.nixMaxJobs;
      };
  };

  launchdArguments = script: [
    "/bin/sh"
    "-c"
    "/bin/wait4path /nix/store && exec ${lib.getExe script}"
  ];

  launchdServiceConfig = {
    Label = cfg.label;
    ProgramArguments = launchdArguments launcherScript;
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
    // lib.optionalAttrs nixDaemon {
      NIX_REMOTE = "unix://${nixDaemonSocket}";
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

  sharedAssertions =
    common.sharedAssertions cfg
    ++ common.sharedGateAssertions {
      inherit gate hasBuiltinGateChecks customGateExecutable;
    };
in
{
  options.services.garimpo-worker =
    (common.sharedOptions {
      inherit self pkgs cfg;
      defaultName = config.networking.hostName or "darwin-worker";
      defaultOwnerActiveText = ''
        null, which counts the owner as present for 5 minutes after each key press or
        mouse move (`HIDIdleTime` of `ioreg`).
      '';
      nixDaemonDescription = ''
        Run a second Nix daemon with launchd, so that CI builds run at the
        worker's nice value and background IO priority. The host's own daemon
        keeps its settings. Both daemons use the same store. macOS has no
        cgroups, so nothing caps the memory of builds: resources.nixCores,
        resources.nixMaxJobs, ownerBudgets and the memory limits in pressure
        bound it instead.
      '';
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

      alwaysOn = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = ''
          Keep the Mac awake while garimpo-worker runs. The launcher starts
          caffeinate -s -i -w <worker pid> right before exec, so macOS skips idle
          sleep, and system sleep on AC power, until the worker exits, while the
          worker stays the launchd job process that receives SIGTERM for draining.
          Defaults to true when preset = "dedicated".
        '';
      };

      caffeinatePerJob = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = ''
          Prevent macOS idle and AC system sleep only while a job is running,
          until its result is reported, by running caffeinate -i -s -w <worker
          pid> on confirmed AC power and -i -w <worker pid> otherwise.
          The workstation preset enables this independently of alwaysOn.
        '';
      };

      caffeinatePath = lib.mkOption {
        type = lib.types.str;
        default = "/usr/bin/caffeinate";
        description = ''
          Absolute path to caffeinate used when alwaysOn or caffeinatePerJob is
          enabled.
        '';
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
            workstationMode follows preset when set, otherwise it is true in
            agent mode or when availabilityGate is enabled.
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
          type = lib.types.nullOr (lib.types.ints.between 1 256);
          default = if workstationMode then 4 else null;
          defaultText = lib.literalExpression "if workstationMode then 4 else null";
          description = ''
            Upper limit for Nix builder cores enforced by garimpo-worker in job
            NIX_CONFIG and nix build --cores (required because macOS multi-user
            nix-daemon ignores client nice/ProcessType).
          '';
        };

        nixMaxJobs = lib.mkOption {
          type = lib.types.nullOr (lib.types.ints.between 1 256);
          default = if workstationMode then 1 else null;
          defaultText = lib.literalExpression "if workstationMode then 1 else null";
          description = ''
            Explicit Nix max-jobs enforced by garimpo-worker in job NIX_CONFIG.
          '';
        };
      };

      availabilityGate =
        (common.sharedGateOptions {
          enableDescription = "fail-closed local availability gate for macOS";
          commandDescription = ''
            Optional custom executable hook (exit 0 = available, non-zero = veto).
          '';
          maxRootDiskPercentDefault = if budgeted then null else 85;
          maxRootDiskPercentDescription = "Maximum root volume usage percent before vetoing.";
          intervalSecondsDefault = 15;
        })
        // {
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

          requireFullWake = lib.mkOption {
            type = lib.types.bool;
            default = gate.requireAcPower;
            defaultText = lib.literalExpression ''
              config.services.garimpo-worker.availabilityGate.requireAcPower
            '';
            description = ''
              Check for full wake in the standalone availability gate before leases.
              The macOS worker also checks wake state before every lease, even
              without an external gate. A wake veto does not stop running jobs.
            '';
          };

          pmsetPath = lib.mkOption {
            type = lib.types.str;
            default = "/usr/bin/pmset";
            description = "Absolute path to pmset used for AC-power detection.";
          };

          minIdleSeconds = lib.mkOption {
            type = lib.types.nullOr lib.types.ints.positive;
            default = if budgeted then null else 600;
            defaultText = lib.literalExpression "if ownerBudgets.away != null then null else 600";
            description = ''
              Minimum HID user idle time in seconds (ioreg IOHIDSystem) before
              allowing jobs. Set to null on headless Macs.
            '';
          };

          ioregPath = lib.mkOption {
            type = lib.types.str;
            default = "/usr/sbin/ioreg";
            description = "Absolute path to ioreg used for wake and HID idle detection.";
          };

          installCtl = lib.mkOption {
            type = lib.types.bool;
            default = true;
            description = ''
              Install garimpo-worker-ctl, which pauses and resumes the worker, when
              the gate or ownerBudgets.away is set.
            '';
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
    nix.settings = lib.mkMerge [
      (common.cacheSettings cfg)
      (common.nixGcSettings cfg)
    ];
    services.garimpo-worker = lib.mkMerge [
      (common.sharedPresetConfig cfg)
      (common.sharedNixGcDefaults cfg)
      {
        availabilityGate.leaseMaxRootDiskPercent = lib.mkIf (gate.maxRootDiskPercent != null) (
          lib.mkDefault (common.defaultLeaseDiskPercent gate.maxRootDiskPercent)
        );
      }
      (lib.mkIf (cfg.preset == "dedicated") {
        mode = lib.mkDefault "daemon";
        alwaysOn = lib.mkDefault true;
      })
      (lib.mkIf (cfg.preset == "workstation") {
        mode = lib.mkDefault "agent";
        alwaysOn = lib.mkDefault false;
        caffeinatePerJob = lib.mkDefault true;
        availabilityGate = {
          requireAcPower = lib.mkDefault true;
          requireFullWake = lib.mkDefault true;
          minIdleSeconds = lib.mkIf (!budgeted) (lib.mkDefault 600);
        };
      })
    ];

    assertions = sharedAssertions ++ [
      {
        assertion = !usesCaffeinate || common.isNonRootHostPath cfg.caffeinatePath;
        message = ''
          services.garimpo-worker.caffeinatePath must be a non-root absolute path
          when alwaysOn or caffeinatePerJob is enabled.
        '';
      }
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
            needsIoreg = gate.minIdleSeconds != null || gate.requireFullWake;
            ok = !needsIoreg || common.isNonRootHostPath gate.ioregPath;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.ioregPath must be a non-root
          absolute path.
        '';
      }
    ];

    environment.systemPackages = lib.mkIf (gate.installCtl && (gate.enable || budgeted)) [
      ctlScript
    ];

    system.activationScripts.postActivation.text =
      lib.mkIf (cfg.mode == "daemon" && cfg.user != null)
        ''
          mkdir -p ${pauseDir}
          chown ${if cfg.owner == null then "root" else lib.escapeShellArg cfg.owner} ${pauseDir}
          chmod 0755 ${pauseDir}
          mkdir -p ${lib.escapeShellArg daemonStateDir}
          chown ${lib.escapeShellArg daemonOwner} ${lib.escapeShellArg daemonStateDir}
          chmod 0700 ${lib.escapeShellArg daemonStateDir}
        '';

    launchd.user.agents = lib.mkIf (cfg.mode == "agent") {
      garimpo-worker = {
        serviceConfig = launchdServiceConfig;
      };
    };

    launchd.daemons = lib.mkMerge [
      (lib.mkIf (cfg.mode == "daemon") {
        garimpo-worker = {
          serviceConfig = launchdServiceConfig;
        };
      })
      (lib.mkIf nixDaemon {
        garimpo-nix-daemon = {
          serviceConfig = {
            Label = "org.garimpo.nix-daemon";
            ProgramArguments = launchdArguments nixDaemonScript;
            RunAtLoad = true;
            KeepAlive = true;
            ProcessType = res.processType;
            Nice = res.nice;
            LowPriorityIO = res.lowPriorityIO;
            LowPriorityBackgroundIO = res.lowPriorityBackgroundIO;
            SoftResourceLimits.NumberOfFiles = 1048576;
          };
        };
      })
    ];
  };
}
