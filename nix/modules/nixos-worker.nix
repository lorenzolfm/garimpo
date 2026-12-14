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
  podman = cfg.rootlessPodman;
  res = cfg.resources;
  sched = cfg.schedule;
  workstationMode = sched.enable || gate.enable;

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
    || gate.checkSystemdInhibit
    || gate.conflictUnits != [ ]
    || gate.timeWindow.enable
    || gate.vetoProcesses.exact != [ ]
    || gate.vetoProcesses.pattern != [ ]
    || gate.nvidia.enable
    || gate.minAvailableMemoryGiB != null
    || gate.maxRootDiskPercent != null;

  timeWindowCheck =
    let
      startMin = common.timeToMinutes gate.timeWindow.start;
      endMin = common.timeToMinutes gate.timeWindow.end;
      outsideCondition =
        if startMin < endMin then
          ''[ "$now_min" -lt ${toString startMin} ] || [ "$now_min" -ge ${toString endMin} ]''
        else
          ''[ "$now_min" -lt ${toString startMin} ] && [ "$now_min" -ge ${toString endMin} ]'';
    in
    ''
      tz=${lib.escapeShellArg gate.timeWindow.timezone}
      tzdir=${lib.escapeShellArg "${pkgs.tzdata}/share/zoneinfo"}
      if [ ! -f "$tzdir/$tz" ]; then
        exit 1
      fi
      hhmm="$(TZ=":$tzdir/$tz" date +%H%M)" || exit 1
      if [[ ! "$hhmm" =~ ^[0-9]{4}$ ]]; then
        exit 1
      fi
      now_min=$((10#''${hhmm:0:2} * 60 + 10#''${hhmm:2:2}))
      if ${outsideCondition}; then
        exit 1
      fi
    '';

  exactProcessRegex = lib.concatStringsSep "|" (map common.escapeEre gate.vetoProcesses.exact);
  patternProcessRegex = lib.concatStringsSep "|" gate.vetoProcesses.pattern;
  ignoredClientsList = lib.concatStringsSep "\n" gate.nvidia.ignoredClients;

  builtinGateScript = pkgs.writeShellApplication {
    name = "garimpo-availability-gate";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.gawk
      pkgs.gnugrep
    ]
    ++ lib.optionals (gate.checkSystemdInhibit || gate.conflictUnits != [ ]) [ pkgs.systemd ]
    ++ lib.optionals (gate.vetoProcesses.exact != [ ] || gate.vetoProcesses.pattern != [ ]) [
      pkgs.procps
    ];
    text = ''
      ${lib.optionalString (gate.inhibitFile != null) ''
        if [ -e ${lib.escapeShellArg gate.inhibitFile} ]; then
          exit 1
        fi
      ''}

      ${lib.optionalString gate.checkSystemdInhibit ''
        inhibitors="$(systemd-inhibit --list --no-legend)" || exit 1
        grep_status=0
        grep -qiF -- ${lib.escapeShellArg gate.inhibitPattern} <<<"$inhibitors" || grep_status=$?
        if [ "$grep_status" -ne 1 ]; then
          exit 1
        fi
      ''}

      ${lib.concatMapStringsSep "\n" (unit: ''
        unit_state="$(systemctl show --property=ActiveState --value \
          -- ${lib.escapeShellArg unit})" || exit 1
        case "$unit_state" in
          inactive | failed) ;;
          *) exit 1 ;;
        esac
      '') gate.conflictUnits}

      ${lib.optionalString gate.timeWindow.enable timeWindowCheck}

      ${lib.optionalString (gate.vetoProcesses.exact != [ ]) ''
        pgrep_status=0
        pgrep -xi -- ${lib.escapeShellArg exactProcessRegex} >/dev/null || pgrep_status=$?
        if [ "$pgrep_status" -ne 1 ]; then
          exit 1
        fi
      ''}

      ${lib.optionalString (gate.vetoProcesses.pattern != [ ]) ''
        pgrep_status=0
        pgrep -fi -- ${lib.escapeShellArg patternProcessRegex} >/dev/null || pgrep_status=$?
        if [ "$pgrep_status" -ne 1 ]; then
          exit 1
        fi
      ''}

      ${lib.optionalString gate.nvidia.enable ''
        nvidia_smi=${lib.escapeShellArg gate.nvidia.nvidiaSmiPath}
        if [ ! -x "$nvidia_smi" ]; then
          exit 1
        fi
        gpu_utils="$("$nvidia_smi" --query-gpu=utilization.gpu \
          --format=csv,noheader,nounits)" || exit 1
        if [ -z "$gpu_utils" ]; then
          exit 1
        fi
        while IFS= read -r util; do
          util="$(printf '%s' "$util" | tr -d '[:space:]')"
          if [[ ! "$util" =~ ^[0-9]+$ ]] \
            || [ "$util" -gt ${toString gate.nvidia.maxUtilizationPercent} ]; then
            exit 1
          fi
        done <<<"$gpu_utils"

        compute_apps="$("$nvidia_smi" --query-compute-apps=pid \
          --format=csv,noheader | tr -d '[:space:]')" || exit 1
        if [ -n "$compute_apps" ]; then
          exit 1
        fi

        pmon_out="$("$nvidia_smi" pmon -c 1)" || exit 1
        GARIMPO_IGNORED_GPU_CLIENTS=${lib.escapeShellArg ignoredClientsList} awk '
          BEGIN {
            n = split(ENVIRON["GARIMPO_IGNORED_GPU_CLIENTS"], items, "\n")
            for (i = 1; i <= n; i++) {
              if (items[i] != "") ignored[items[i]] = 1
            }
            cmd_col = 0
            found = 0
          }
          /^#/ {
            if ($1 == "#" && $2 == "gpu" && $NF == "command") {
              cmd_col = NF - 1
            } else if ($1 == "#gpu" && $NF == "command") {
              cmd_col = NF
            }
            next
          }
          cmd_col > 0 && $2 ~ /^[0-9]+$/ && $3 ~ /[CG]/ {
            cmd = $cmd_col
            for (i = cmd_col + 1; i <= NF; i++) {
              cmd = cmd " " $i
            }
            if (!(cmd in ignored)) {
              found = 1
              exit 1
            }
          }
          END {
            if (found) exit 1
            if (cmd_col == 0) exit 2
            exit 0
          }
        ' <<<"$pmon_out" || exit 1
      ''}

      ${lib.optionalString (gate.maxRootDiskPercent != null) ''
        disk_pct="$(df --output=pcent / | tail -n1 | tr -dc '0-9')"
        if [[ ! "$disk_pct" =~ ^[0-9]+$ ]] \
          || [ "$disk_pct" -ge ${toString gate.maxRootDiskPercent} ]; then
          exit 1
        fi
      ''}

      ${lib.optionalString (gate.minAvailableMemoryGiB != null) ''
        mem_avail_kib="$(awk '/^MemAvailable:/ { print $2; exit }' /proc/meminfo)"
        min_kib=$((${toString gate.minAvailableMemoryGiB} * 1024 * 1024))
        if [[ ! "$mem_avail_kib" =~ ^[0-9]+$ ]] || [ "$mem_avail_kib" -lt "$min_kib" ]; then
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

  gateIntervalArg = lib.escapeShellArg (toString gate.intervalSeconds);
  gateHysteresisArg = lib.escapeShellArg (toString gate.hysteresisSeconds);

  launcherScript = pkgs.writeShellApplication {
    name = "garimpo-worker-launch";
    inheritPath = true;
    text = ''
      export GARIMPO_WORKER_SERVER_URL=${lib.escapeShellArg cfg.serverUrl}
      export GARIMPO_WORKER_NAME=${lib.escapeShellArg cfg.name}
      export GARIMPO_WORKER_STATE_DIR=${lib.escapeShellArg cfg.stateDir}
      export GARIMPO_WORKER_MAX_CONCURRENCY=${lib.escapeShellArg (toString cfg.maxConcurrency)}

      args=(
        run
        --server ${lib.escapeShellArg cfg.serverUrl}
        --name ${lib.escapeShellArg cfg.name}
        --state-dir ${lib.escapeShellArg cfg.stateDir}
        --max-concurrency ${lib.escapeShellArg (toString cfg.maxConcurrency)}
      )

      ${lib.optionalString (cfg.labels != [ ]) ''
        export GARIMPO_WORKER_LABELS=${lib.escapeShellArg (lib.concatStringsSep "," cfg.labels)}
        ${lib.concatMapStringsSep "\n" (label: ''
          args+=(--label ${lib.escapeShellArg label})
        '') cfg.labels}
      ''}

      ${lib.optionalString (cfg.tokenFile != null) ''
        if [ -z "''${CREDENTIALS_DIRECTORY:-}" ] \
          || [ ! -f "$CREDENTIALS_DIRECTORY/token" ] \
          || [ ! -r "$CREDENTIALS_DIRECTORY/token" ] \
          || [ ! -s "$CREDENTIALS_DIRECTORY/token" ]; then
          echo "garimpo-worker: missing systemd token credential" >&2
          exit 1
        fi
        export GARIMPO_WORKER_TOKEN_FILE="$CREDENTIALS_DIRECTORY/token"
        args+=(--token-file "$CREDENTIALS_DIRECTORY/token")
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
        if [ -z "''${CREDENTIALS_DIRECTORY:-}" ] \
          || [ ! -f "$CREDENTIALS_DIRECTORY/attic-token" ] \
          || [ ! -r "$CREDENTIALS_DIRECTORY/attic-token" ] \
          || [ ! -s "$CREDENTIALS_DIRECTORY/attic-token" ]; then
          echo "garimpo-worker: missing systemd attic-token credential" >&2
          exit 1
        fi
        export GARIMPO_WORKER_ATTIC_TOKEN_FILE="$CREDENTIALS_DIRECTORY/attic-token"
        args+=(--attic-token-file "$CREDENTIALS_DIRECTORY/attic-token")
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

  ctlScript = pkgs.writeShellApplication {
    name = "garimpo-worker-ctl";
    runtimeInputs = [
      pkgs.coreutils
      pkgs.systemd
    ];
    text = ''
      if [ "$#" -gt 1 ]; then
        echo "usage: garimpo-worker-ctl [pause|resume|check|status]" >&2
        exit 2
      fi
      inhibit=${lib.escapeShellArg gate.inhibitFile}
      case "''${1:-status}" in
        pause)
          mkdir -p "$(dirname "$inhibit")"
          touch "$inhibit"
          systemctl stop garimpo-worker.service
          echo "garimpo-worker inhibited at $inhibit"
          ;;
        resume)
          rm -f "$inhibit"
          echo "garimpo-worker inhibit cleared"
          ;;
        check)
          if ${lib.escapeShellArg gatePath}; then
            echo "available"
            exit 0
          else
            echo "vetoed"
            exit 1
          fi
          ;;
        status)
          systemctl status garimpo-worker.service --no-pager || true
          if [ -e "$inhibit" ]; then
            echo "inhibit: active ($inhibit)"
          else
            echo "inhibit: none"
          fi
          ;;
        *)
          echo "usage: garimpo-worker-ctl [pause|resume|check|status]" >&2
          exit 2
          ;;
      esac
    '';
  };

  tasksMaxType = lib.types.nullOr (
    lib.types.either lib.types.ints.positive (lib.types.enum [ "infinity" ])
  );

  usesDefaultInhibitDir =
    let
      path = gate.inhibitFile;
    in
    gate.enable && path != null && lib.hasPrefix "/run/garimpo-worker/" path;

  loadCredentials =
    lib.optional (cfg.tokenFile != null) "token:${cfg.tokenFile}"
    ++ lib.optional (cfg.attic.tokenFile != null) "attic-token:${cfg.attic.tokenFile}";

  isNonRootUser = name: common.isUnixName name && name != "root";

  isSandboxHiddenPath =
    path:
    common.isUnderDir "/home" path
    || common.isUnderDir "/root" path
    || common.isUnderDir "/tmp" path
    || common.isUnderDir "/var/tmp" path;

  subIdLimit = 4294967294;

  podmanPathWithCapabilityWrappersBeforeShadowTools = lib.optionals podman.enable [
    "/run/wrappers"
    pkgs.podman
    pkgs.crun
    pkgs.catatonit
  ];

  outerUnitRelaxedForSetuidWrappersAndDelegatedCgroups = podman.enable;
in
{
  options.services.garimpo-worker =
    (common.sharedOptions {
      inherit self pkgs;
      defaultName = config.networking.hostName;
    })
    // {
      user = lib.mkOption {
        type = lib.types.str;
        default = "garimpo-worker";
        description = "Dedicated non-root system user for garimpo-worker.";
      };

      group = lib.mkOption {
        type = lib.types.str;
        default = "garimpo-worker";
        description = "Primary group for garimpo-worker.";
      };

      createUser = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Whether the module creates the dedicated system user and group.";
      };

      stateDir = lib.mkOption {
        type = lib.types.str;
        default = "/var/lib/garimpo-worker";
        description = "Working and state directory for bare git mirrors and caches.";
      };

      enableNix = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = ''
          Provide Nix and Git on PATH and grant access to the host nix-daemon socket.
        '';
      };

      rootlessPodman = {
        enable = lib.mkEnableOption "rootless Podman job isolation (ADR-002)";

        subUidStart = lib.mkOption {
          type = lib.types.ints.unsigned;
          default = 200000;
          description = "Start of the subordinate UID range (must be >= 65536).";
        };

        subUidCount = lib.mkOption {
          type = lib.types.ints.positive;
          default = 65536;
          description = "Size of the subordinate UID range.";
        };

        subGidStart = lib.mkOption {
          type = lib.types.ints.unsigned;
          default = 200000;
          description = "Start of the subordinate GID range (must be >= 65536).";
        };

        subGidCount = lib.mkOption {
          type = lib.types.ints.positive;
          default = 65536;
          description = "Size of the subordinate GID range.";
        };
      };

      resources = {
        cpuWeight = lib.mkOption {
          type = lib.types.ints.between 1 10000;
          default = if workstationMode then 10 else 100;
          defaultText = lib.literalExpression "if workstationMode then 10 else 100";
          description = ''
            cgroup v2 CPUWeight for garimpo-worker.slice (100 for dedicated hosts,
            10 when schedule or availabilityGate is enabled).
          '';
        };

        cpuQuota = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = null;
          example = "1600%";
          description = "Optional cgroup v2 CPUQuota (e.g. \"1600%\" for 16 threads).";
        };

        ioWeight = lib.mkOption {
          type = lib.types.ints.between 1 10000;
          default = if workstationMode then 10 else 100;
          defaultText = lib.literalExpression "if workstationMode then 10 else 100";
          description = ''
            cgroup v2 IOWeight for garimpo-worker.slice (100 for dedicated hosts,
            10 when schedule or availabilityGate is enabled).
          '';
        };

        ioSchedulingClass = lib.mkOption {
          type = lib.types.enum [
            "none"
            "realtime"
            "best-effort"
            "idle"
          ];
          default = if workstationMode then "idle" else "best-effort";
          defaultText = lib.literalExpression ''if workstationMode then "idle" else "best-effort"'';
          description = "systemd IOSchedulingClass for the worker service.";
        };

        cpuSchedulingPolicy = lib.mkOption {
          type = lib.types.enum [
            "other"
            "batch"
            "idle"
          ];
          default = if workstationMode then "idle" else "other";
          defaultText = lib.literalExpression ''if workstationMode then "idle" else "other"'';
          description = "systemd CPUSchedulingPolicy for the worker service.";
        };

        nice = lib.mkOption {
          type = lib.types.ints.between (-20) 19;
          default = if workstationMode then 19 else 0;
          defaultText = lib.literalExpression "if workstationMode then 19 else 0";
          description = "Process nice priority for the worker service.";
        };

        memoryHigh = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = "8G";
          example = "24G";
          description = "cgroup v2 MemoryHigh soft throttling threshold.";
        };

        memoryMax = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = "12G";
          example = "32G";
          description = "cgroup v2 MemoryMax hard ceiling.";
        };

        memorySwapMax = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = "0";
          description = "cgroup v2 MemorySwapMax ceiling (\"0\" disables swap).";
        };

        oomScoreAdjust = lib.mkOption {
          type = lib.types.ints.between (-1000) 1000;
          default = 500;
          description = ''
            OOMScoreAdjust inherited by all worker and job child processes so
            the kernel and earlyoom always sacrifice CI jobs first.
          '';
        };

        tasksMax = lib.mkOption {
          type = tasksMaxType;
          default = 4096;
          description = "cgroup v2 TasksMax ceiling for garimpo-worker.slice.";
        };
      };

      availabilityGate = {
        enable = lib.mkEnableOption "fail-closed local availability gate hook";

        command = lib.mkOption {
          type = lib.types.nullOr (
            lib.types.either lib.types.package (lib.types.either lib.types.path lib.types.str)
          );
          default = null;
          description = ''
            Optional custom executable hook (exit 0 = available, non-zero = veto).
            When combined with built-in checks, runs after all built-in checks pass.
          '';
        };

        inhibitFile = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = "/run/garimpo-worker/inhibit";
          description = "Manual pause sentinel file checked by the built-in gate.";
        };

        checkSystemdInhibit = lib.mkOption {
          type = lib.types.bool;
          default = true;
          description = "Veto when systemd-inhibit lists a lock matching inhibitPattern.";
        };

        inhibitPattern = lib.mkOption {
          type = lib.types.str;
          default = "garimpo";
          description = "Case-insensitive fixed string matched in systemd-inhibit output.";
        };

        conflictUnits = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          default = [ ];
          example = [ "borgmatic.service" ];
          description = "Systemd units that veto worker execution while active.";
        };

        timeWindow = {
          enable = lib.mkEnableOption "hard wall-clock availability window";

          timezone = lib.mkOption {
            type = lib.types.str;
            default = if config.time.timeZone != null then config.time.timeZone else "UTC";
            defaultText = lib.literalExpression ''config.time.timeZone or "UTC"'';
            example = "America/Sao_Paulo";
            description = "IANA timezone used to evaluate the availability window.";
          };

          start = lib.mkOption {
            type = lib.types.str;
            default = "00:30";
            description = "Window start time in HH:MM (24-hour, inclusive).";
          };

          end = lib.mkOption {
            type = lib.types.str;
            default = "06:55";
            description = "Window end time in HH:MM (24-hour, exclusive).";
          };
        };

        vetoProcesses = {
          exact = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [ ];
            example = [
              "obs"
              "reaper"
            ];
            description = "Exact process names (pgrep -xi) that veto worker execution.";
          };

          pattern = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [ ];
            example = [
              "steamwebhelper"
              "gamescope"
              "wine64-preloader"
              "wineserver"
              "proton-ge"
              "/proton"
              "pcsx2"
              "duckstation"
              "assettocorsa"
            ];
            description = "Command-line patterns (pgrep -fi) that veto worker execution.";
          };
        };

        nvidia = {
          enable = lib.mkEnableOption "fail-closed NVIDIA GPU utilization and client veto";

          nvidiaSmiPath = lib.mkOption {
            type = lib.types.str;
            default = "/run/current-system/sw/bin/nvidia-smi";
            description = "Absolute path to nvidia-smi used by the GPU gate.";
          };

          maxUtilizationPercent = lib.mkOption {
            type = lib.types.ints.between 0 100;
            default = 15;
            description = "Maximum allowed GPU utilization percent before vetoing.";
          };

          ignoredClients = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [
              "Hyprland"
              "Xwayland"
              "gnome-shell"
              "Xorg"
            ];
            description = "Compositor process names ignored in nvidia-smi pmon output.";
          };

          devices = lib.mkOption {
            type = lib.types.listOf lib.types.str;
            default = [
              "/dev/nvidiactl"
              "/dev/nvidia0"
            ];
            description = "NVIDIA device nodes allowed under DevicePolicy=closed.";
          };
        };

        minAvailableMemoryGiB = lib.mkOption {
          type = lib.types.nullOr lib.types.ints.positive;
          default = null;
          example = 16;
          description = "Minimum MemAvailable in GiB required before allowing jobs.";
        };

        maxRootDiskPercent = lib.mkOption {
          type = lib.types.nullOr (lib.types.ints.between 1 99);
          default = null;
          example = 75;
          description = "Maximum root filesystem usage percent before vetoing.";
        };

        intervalSeconds = lib.mkOption {
          type = lib.types.ints.positive;
          default = if gate.nvidia.enable then 15 else 5;
          defaultText = lib.literalExpression "if availabilityGate.nvidia.enable then 15 else 5";
          description = "Polling interval in seconds for in-flight gate re-checks.";
        };

        hysteresisSeconds = lib.mkOption {
          type = lib.types.ints.unsigned;
          default = 600;
          description = "Cooldown seconds after a veto clears before resuming leases.";
        };

        installCtl = lib.mkOption {
          type = lib.types.bool;
          default = true;
          description = ''
            Install the garimpo-worker-ctl helper when the gate and inhibitFile
            are enabled.
          '';
        };

        retryCalendar = lib.mkOption {
          type = lib.types.str;
          default = "*:0/5";
          description = ''
            Systemd OnCalendar expression used to re-check ExecCondition when
            availabilityGate.enable is true and schedule.enable is false.
          '';
        };
      };

      schedule = {
        enable = lib.mkEnableOption "timer-driven off-hours scheduling (ADR-002)";

        onCalendar = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          default = [
            "*-*-* 00:30,45:00"
            "*-*-* 01..05:00/15:00"
            "*-*-* 06:00,15,30:00"
          ];
          description = "Systemd OnCalendar specs that trigger garimpo-worker.service.";
        };

        stopAt = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = "*-*-* 06:59:00";
          description = ''
            Optional hard wall-clock OnCalendar safety net that runs
            systemctl stop garimpo-worker.service.
          '';
        };

        runtimeMaxSec = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = "6h30m";
          description = "Fallback RuntimeMaxSec ceiling when scheduled mode is enabled.";
        };
      };
    };

  config = lib.mkIf cfg.enable {
    assertions = (common.sharedAssertions cfg) ++ [
      {
        assertion = isNonRootUser cfg.user;
        message = "services.garimpo-worker.user must be a valid non-root Unix user name.";
      }
      {
        assertion = isNonRootUser cfg.group;
        message = "services.garimpo-worker.group must be a valid non-root Unix group name.";
      }
      {
        assertion = common.isSecretPath cfg.stateDir && !isSandboxHiddenPath cfg.stateDir;
        message = ''
          services.garimpo-worker.stateDir must be an absolute non-root host
          path outside /nix/store, /home, /root, /tmp, and /var/tmp.
        '';
      }
      {
        assertion = !(podman.enable && cfg.environment ? XDG_RUNTIME_DIR);
        message = ''
          services.garimpo-worker.environment must not override XDG_RUNTIME_DIR
          when rootlessPodman.enable is true.
        '';
      }
      {
        assertion = res.cpuQuota == null || common.isCpuQuota res.cpuQuota;
        message = ''
          services.garimpo-worker.resources.cpuQuota must be a percentage like
          "400%" or "1600%".
        '';
      }
      {
        assertion = res.memoryHigh == null || common.isSystemdSize res.memoryHigh;
        message = ''
          services.garimpo-worker.resources.memoryHigh must be a valid systemd
          memory limit (e.g. "8G", "24G", "infinity").
        '';
      }
      {
        assertion = res.memoryMax == null || common.isSystemdSize res.memoryMax;
        message = ''
          services.garimpo-worker.resources.memoryMax must be a valid systemd
          memory limit (e.g. "12G", "32G", "infinity").
        '';
      }
      {
        assertion =
          res.memoryHigh == null
          || res.memoryMax == null
          || !common.isSystemdSize res.memoryHigh
          || !common.isSystemdSize res.memoryMax
          || common.systemdSizeLeq res.memoryHigh res.memoryMax;
        message = ''
          services.garimpo-worker.resources.memoryHigh must be less than or
          equal to resources.memoryMax.
        '';
      }
      {
        assertion = res.memorySwapMax == null || common.isSystemdSize res.memorySwapMax;
        message = ''
          services.garimpo-worker.resources.memorySwapMax must be a valid
          systemd memory limit (e.g. "0", "4G", "infinity").
        '';
      }
      {
        assertion =
          !podman.enable
          || (
            podman.subUidStart >= 65536
            && podman.subUidCount >= 65536
            && podman.subUidStart + podman.subUidCount <= subIdLimit
          );
        message = ''
          services.garimpo-worker.rootlessPodman subUid range must start at
          >= 65536, have count >= 65536, and stay within 32-bit UID bounds.
        '';
      }
      {
        assertion =
          !podman.enable
          || (
            podman.subGidStart >= 65536
            && podman.subGidCount >= 65536
            && podman.subGidStart + podman.subGidCount <= subIdLimit
          );
        message = ''
          services.garimpo-worker.rootlessPodman subGid range must start at
          >= 65536, have count >= 65536, and stay within 32-bit GID bounds.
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
            path = gate.inhibitFile;
            ok = path == null || (common.isNonRootHostPath path && !isSandboxHiddenPath path);
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.inhibitFile must be a
          non-root absolute path outside /home, /root, /tmp, and /var/tmp.
        '';
      }
      {
        assertion =
          let
            ok = common.isSingleLineNonEmpty gate.inhibitPattern;
          in
          !gate.enable || !gate.checkSystemdInhibit || ok;
        message = ''
          services.garimpo-worker.availabilityGate.inhibitPattern must be a
          non-empty single-line string when checkSystemdInhibit is enabled.
        '';
      }
      {
        assertion = !gate.enable || lib.all common.isSystemdUnit gate.conflictUnits;
        message = ''
          services.garimpo-worker.availabilityGate.conflictUnits must contain
          valid systemd unit names.
        '';
      }
      {
        assertion =
          let
            ok = common.isTimezone gate.timeWindow.timezone;
          in
          !gate.enable || !gate.timeWindow.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.timeWindow.timezone must be
          a valid IANA timezone name (e.g. "UTC", "America/Sao_Paulo").
        '';
      }
      {
        assertion =
          !gate.enable
          || !gate.timeWindow.enable
          || (
            common.isTimeOfDay gate.timeWindow.start
            && common.isTimeOfDay gate.timeWindow.end
            && gate.timeWindow.start != gate.timeWindow.end
          );
        message = ''
          services.garimpo-worker.availabilityGate.timeWindow start and end
          must be distinct HH:MM 24-hour times.
        '';
      }
      {
        assertion =
          !gate.enable
          || lib.all (
            p: common.isSingleLineNonEmpty p && builtins.stringLength p <= 15
          ) gate.vetoProcesses.exact;
        message = ''
          services.garimpo-worker.availabilityGate.vetoProcesses.exact entries
          must be non-empty single-line names of at most 15 characters
          (Linux /proc/<pid>/comm limit).
        '';
      }
      {
        assertion = !gate.enable || lib.all common.isSingleLineNonEmpty gate.vetoProcesses.pattern;
        message = ''
          services.garimpo-worker.availabilityGate.vetoProcesses.pattern
          entries must be non-empty single-line patterns.
        '';
      }
      {
        assertion =
          let
            ok = common.isNonRootHostPath gate.nvidia.nvidiaSmiPath;
          in
          !gate.enable || !gate.nvidia.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.nvidia.nvidiaSmiPath must be
          a non-root absolute path.
        '';
      }
      {
        assertion =
          let
            ok = lib.all common.isSafeIdentifier gate.nvidia.ignoredClients;
          in
          !gate.enable || !gate.nvidia.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.nvidia.ignoredClients must
          contain plain process names matching [A-Za-z0-9_][A-Za-z0-9._-]*.
        '';
      }
      {
        assertion =
          !gate.enable
          || !gate.nvidia.enable
          || (gate.nvidia.devices != [ ] && lib.all common.isDevicePath gate.nvidia.devices);
        message = ''
          services.garimpo-worker.availabilityGate.nvidia.devices must list at
          least one valid /dev/* path.
        '';
      }
      {
        assertion = !gate.enable || sched.enable || common.isSingleLineNonEmpty gate.retryCalendar;
        message = ''
          services.garimpo-worker.availabilityGate.retryCalendar must be a
          non-empty single-line systemd OnCalendar expression.
        '';
      }
      {
        assertion =
          let
            ok = sched.onCalendar != [ ] && lib.all common.isSingleLineNonEmpty sched.onCalendar;
          in
          !sched.enable || ok;
        message = ''
          services.garimpo-worker.schedule.onCalendar must contain at least one
          non-empty single-line systemd OnCalendar expression.
        '';
      }
      {
        assertion =
          let
            ok = sched.stopAt == null || common.isSingleLineNonEmpty sched.stopAt;
          in
          !sched.enable || ok;
        message = ''
          services.garimpo-worker.schedule.stopAt must be null or a non-empty
          single-line systemd OnCalendar expression.
        '';
      }
      {
        assertion =
          let
            ok = sched.runtimeMaxSec == null || common.isSingleLineNonEmpty sched.runtimeMaxSec;
          in
          !sched.enable || ok;
        message = ''
          services.garimpo-worker.schedule.runtimeMaxSec must be null or a
          non-empty single-line systemd duration.
        '';
      }
    ];

    users.groups = lib.mkIf (cfg.createUser && isNonRootUser cfg.group) {
      ${cfg.group} = { };
    };

    users.users = lib.mkIf (cfg.createUser && isNonRootUser cfg.user) {
      ${cfg.user} = {
        isSystemUser = true;
        inherit (cfg) group;
        home = cfg.stateDir;
        createHome = true;
        description = "garimpo CI and fuzzing worker";
      }
      // lib.optionalAttrs podman.enable {
        subUidRanges = [
          {
            startUid = podman.subUidStart;
            count = podman.subUidCount;
          }
        ];
        subGidRanges = [
          {
            startGid = podman.subGidStart;
            count = podman.subGidCount;
          }
        ];
      };
    };

    systemd = {
      slices.garimpo-worker = {
        description = "Resource-contained slice for garimpo-worker";
        sliceConfig = {
          CPUAccounting = true;
          MemoryAccounting = true;
          IOAccounting = true;
          CPUWeight = res.cpuWeight;
          IOWeight = res.ioWeight;
        }
        // lib.optionalAttrs (res.cpuQuota != null) { CPUQuota = res.cpuQuota; }
        // lib.optionalAttrs (res.memoryHigh != null) { MemoryHigh = res.memoryHigh; }
        // lib.optionalAttrs (res.memoryMax != null) { MemoryMax = res.memoryMax; }
        // lib.optionalAttrs (res.memorySwapMax != null) { MemorySwapMax = res.memorySwapMax; }
        // lib.optionalAttrs (res.tasksMax != null) { TasksMax = res.tasksMax; };
      };

      tmpfiles.rules = [
        "d ${cfg.stateDir} 0700 ${cfg.user} ${cfg.group} -"
      ]
      ++ lib.optional usesDefaultInhibitDir "d /run/garimpo-worker 0755 root root -";

      services.garimpo-worker = {
        description = "garimpo CI and fuzzing worker";
        after = [
          "network-online.target"
        ]
        ++ lib.optional (config.services.tailscale.enable or false) "tailscaled.service";
        wants = [ "network-online.target" ];
        wantedBy = lib.optionals (!sched.enable) [ "multi-user.target" ];
        restartIfChanged = !sched.enable;

        path =
          podmanPathWithCapabilityWrappersBeforeShadowTools
          ++ lib.optionals cfg.enableNix [
            config.nix.package
            pkgs.nix-eval-jobs
            pkgs.git
            pkgs.coreutils
          ]
          ++ lib.optional (cfg.attic.endpoint != null) pkgs.attic-client
          ++ lib.optional (
            gate.enable && (customGateExecutable == null || hasBuiltinGateChecks)
          ) builtinGateScript
          ++ cfg.extraPackages;

        environment = {
          RUST_LOG = cfg.logLevel;
        }
        // lib.optionalAttrs podman.enable {
          XDG_RUNTIME_DIR = "/run/garimpo-worker-runtime";
        }
        // cfg.environment;

        serviceConfig = {
          Type = "simple";
          User = cfg.user;
          Group = cfg.group;
          Slice = "garimpo-worker.slice";
          WorkingDirectory = cfg.stateDir;
          ExecStart = lib.getExe launcherScript;
          TimeoutStopSec = "${toString cfg.timeoutStopSec}s";
          KillMode = "control-group";
          UMask = "0077";

          Nice = res.nice;
          CPUSchedulingPolicy = res.cpuSchedulingPolicy;
          IOSchedulingClass = res.ioSchedulingClass;
          OOMScoreAdjust = res.oomScoreAdjust;

          PrivateTmp = true;
          ProtectHome = true;
          ProtectSystem = "strict";
          PrivateDevices = !(gate.enable && gate.nvidia.enable);
          DevicePolicy = "closed";
          ProtectKernelTunables = true;
          ProtectKernelModules = true;
          ProtectKernelLogs = true;
          ProtectControlGroups = !outerUnitRelaxedForSetuidWrappersAndDelegatedCgroups;
          ProtectClock = true;
          ProtectHostname = true;
          LockPersonality = true;
          RestrictRealtime = true;
          RestrictSUIDSGID = !outerUnitRelaxedForSetuidWrappersAndDelegatedCgroups;
          NoNewPrivileges = !outerUnitRelaxedForSetuidWrappersAndDelegatedCgroups;
          SystemCallArchitectures = "native";
          RestrictAddressFamilies = [
            "AF_UNIX"
            "AF_INET"
            "AF_INET6"
          ]
          ++ lib.optional podman.enable "AF_NETLINK";
          ReadWritePaths = [
            cfg.stateDir
          ]
          ++ lib.optional cfg.enableNix "-/nix/var/nix/daemon-socket";
          InaccessiblePaths = [
            "-/var/lib/sops-nix"
            "-/run/docker.sock"
          ];
        }
        // lib.optionalAttrs (gate.enable && gate.nvidia.enable) {
          DeviceAllow = map (dev: "${dev} rw") gate.nvidia.devices;
        }
        // lib.optionalAttrs podman.enable {
          Delegate = true;
          RuntimeDirectory = "garimpo-worker-runtime";
          RuntimeDirectoryMode = "0700";
        }
        // lib.optionalAttrs (loadCredentials != [ ]) {
          LoadCredential = loadCredentials;
        }
        // lib.optionalAttrs (gatePath != null) {
          ExecCondition = gatePath;
        }
        // lib.optionalAttrs (!sched.enable) {
          Restart = "on-failure";
          RestartSec = "10s";
        }
        // lib.optionalAttrs (sched.enable && sched.runtimeMaxSec != null) {
          RuntimeMaxSec = sched.runtimeMaxSec;
        };
      };

      timers.garimpo-worker = lib.mkIf (sched.enable || gate.enable) {
        description =
          if sched.enable then
            "Scheduled trigger for garimpo-worker"
          else
            "Availability-gate retry trigger for garimpo-worker";
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnCalendar = if sched.enable then sched.onCalendar else [ gate.retryCalendar ];
          Persistent = false;
          Unit = "garimpo-worker.service";
        };
      };

      services.garimpo-worker-stop = lib.mkIf (sched.enable && sched.stopAt != null) {
        description = "Hard wall-clock stop safety net for garimpo-worker";
        serviceConfig = {
          Type = "oneshot";
          ExecStart = "${pkgs.systemd}/bin/systemctl stop garimpo-worker.service";
        };
      };

      timers.garimpo-worker-stop = lib.mkIf (sched.enable && sched.stopAt != null) {
        description = "Hard wall-clock stop timer for garimpo-worker";
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnCalendar = sched.stopAt;
          AccuracySec = "1s";
          Persistent = false;
          Unit = "garimpo-worker-stop.service";
        };
      };
    };

    environment.systemPackages = lib.optional (
      gate.enable && gate.installCtl && gate.inhibitFile != null
    ) ctlScript;
  };
}
