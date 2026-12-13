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
      hhmm="$(TZ=${lib.escapeShellArg gate.timeWindow.timezone} date +%H%M)" || exit 1
      if [[ ! "$hhmm" =~ ^[0-9]{4}$ ]]; then
        exit 1
      fi
      now_min=$((10#''${hhmm:0:2} * 60 + 10#''${hhmm:2:2}))
      if ${outsideCondition}; then
        exit 1
      fi
    '';

  exactProcessRegex = lib.concatStringsSep "|" gate.vetoProcesses.exact;
  patternProcessRegex = lib.concatStringsSep "|" gate.vetoProcesses.pattern;
  ignoredClientsRegex =
    if gate.nvidia.ignoredClients == [ ] then
      "^$"
    else
      "^(${lib.concatStringsSep "|" gate.nvidia.ignoredClients})$";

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
        if grep -qiF -- ${lib.escapeShellArg gate.inhibitPattern} <<<"$inhibitors"; then
          exit 1
        fi
      ''}

      ${lib.concatMapStringsSep "\n" (unit: ''
        if systemctl is-active --quiet -- ${lib.escapeShellArg unit}; then
          exit 1
        fi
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
        gpu_clients="$(awk \
          -v ignored=${lib.escapeShellArg ignoredClientsRegex} \
          '!/^#/ && $2 ~ /^[0-9]+$/ && $3 ~ /[CG]/ && $NF !~ ignored { print $2 }' \
          <<<"$pmon_out")"
        if [ -n "$gpu_clients" ]; then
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
          || [ ! -r "$CREDENTIALS_DIRECTORY/token" ]; then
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
          || [ ! -r "$CREDENTIALS_DIRECTORY/attic-token" ]; then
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
      inhibit=${lib.escapeShellArg gate.inhibitFile}
      case "''${1:-status}" in
        pause)
          mkdir -p "$(dirname "$inhibit")"
          touch "$inhibit"
          systemctl stop garimpo-worker.service || true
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
          default = 10;
          description = "cgroup v2 CPUWeight for garimpo-worker.slice (default 10 vs 100).";
        };

        cpuQuota = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = null;
          example = "1600%";
          description = "Optional cgroup v2 CPUQuota (e.g. \"1600%\" for 16 threads).";
        };

        ioWeight = lib.mkOption {
          type = lib.types.ints.between 1 10000;
          default = 10;
          description = "cgroup v2 IOWeight for garimpo-worker.slice.";
        };

        ioSchedulingClass = lib.mkOption {
          type = lib.types.enum [
            "none"
            "realtime"
            "best-effort"
            "idle"
          ];
          default = "idle";
          description = "systemd IOSchedulingClass for the worker service.";
        };

        cpuSchedulingPolicy = lib.mkOption {
          type = lib.types.enum [
            "other"
            "batch"
            "idle"
          ];
          default = "idle";
          description = "systemd CPUSchedulingPolicy for the worker service.";
        };

        nice = lib.mkOption {
          type = lib.types.ints.between (-20) 19;
          default = 19;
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
            default = "UTC";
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
          default = 5;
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
        assertion = cfg.user != "" && cfg.user != "root";
        message = "services.garimpo-worker.user must be a non-root user.";
      }
      {
        assertion = cfg.group != "" && cfg.group != "root";
        message = "services.garimpo-worker.group must be a non-root group.";
      }
      {
        assertion = common.isAbsoluteHostPath cfg.stateDir;
        message = "services.garimpo-worker.stateDir must be an absolute path.";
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
        assertion = res.memorySwapMax == null || common.isSystemdSize res.memorySwapMax;
        message = ''
          services.garimpo-worker.resources.memorySwapMax must be a valid
          systemd memory limit (e.g. "0", "4G", "infinity").
        '';
      }
      {
        assertion = !podman.enable || podman.subUidStart >= 65536;
        message = ''
          services.garimpo-worker.rootlessPodman.subUidStart must be >= 65536
          to stay disjoint from host UIDs.
        '';
      }
      {
        assertion = !podman.enable || podman.subGidStart >= 65536;
        message = ''
          services.garimpo-worker.rootlessPodman.subGidStart must be >= 65536
          to stay disjoint from host GIDs.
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
            ok = customGateExecutable == null || common.isAbsoluteHostPath customGateExecutable;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.command must resolve to an
          absolute path.
        '';
      }
      {
        assertion =
          let
            ok = gate.inhibitFile == null || common.isAbsoluteHostPath gate.inhibitFile;
          in
          !gate.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.inhibitFile must be an
          absolute path.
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
          let
            ok = common.isAbsoluteHostPath gate.nvidia.nvidiaSmiPath;
          in
          !gate.enable || !gate.nvidia.enable || ok;
        message = ''
          services.garimpo-worker.availabilityGate.nvidia.nvidiaSmiPath must be
          an absolute path.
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
          contain plain process names matching [A-Za-z0-9._-]+.
        '';
      }
      {
        assertion =
          !gate.enable
          || !gate.nvidia.enable
          || (gate.nvidia.devices != [ ] && lib.all (lib.hasPrefix "/dev/") gate.nvidia.devices);
        message = ''
          services.garimpo-worker.availabilityGate.nvidia.devices must list at
          least one /dev/* path.
        '';
      }
      {
        assertion = !sched.enable || sched.onCalendar != [ ];
        message = ''
          services.garimpo-worker.schedule.onCalendar must be non-empty when
          schedule.enable is true.
        '';
      }
    ];

    users.groups = lib.mkIf (cfg.createUser && cfg.group != "" && cfg.group != "root") {
      ${cfg.group} = { };
    };

    users.users = lib.mkIf (cfg.createUser && cfg.user != "" && cfg.user != "root") {
      ${cfg.user} = {
        isSystemUser = true;
        group = cfg.group;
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

    systemd.slices.garimpo-worker = {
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

    systemd.tmpfiles.rules = [
      "d ${cfg.stateDir} 0700 ${cfg.user} ${cfg.group} -"
    ]
    ++ lib.optional usesDefaultInhibitDir "d /run/garimpo-worker 0755 root root -";

    systemd.services.garimpo-worker = {
      description = "garimpo CI and fuzzing worker";
      after = [
        "network-online.target"
      ]
      ++ lib.optional (config.services.tailscale.enable or false) "tailscaled.service";
      wants = [ "network-online.target" ];
      wantedBy = lib.optionals (!sched.enable) [ "multi-user.target" ];
      restartIfChanged = !sched.enable;

      # Keep /run/wrappers first for rootless Podman so NixOS's capability-bearing
      # newuidmap/newgidmap wrappers are never shadowed by unprivileged shadow tools.
      path =
        lib.optionals podman.enable [
          "/run/wrappers"
          pkgs.podman
          pkgs.crun
          pkgs.catatonit
        ]
        ++ lib.optionals cfg.enableNix [
          config.nix.package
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

        # Priority & OOM protection (inherited by all child job processes).
        Nice = res.nice;
        CPUSchedulingPolicy = res.cpuSchedulingPolicy;
        IOSchedulingClass = res.ioSchedulingClass;
        OOMScoreAdjust = res.oomScoreAdjust;

        # Host hardening. When rootlessPodman is enabled, NoNewPrivileges,
        # RestrictSUIDSGID, and ProtectControlGroups are relaxed on the outer
        # unit so newuidmap/newgidmap wrappers and delegated cgroup v2 work;
        # inner job containers enforce --security-opt=no-new-privileges:true.
        PrivateTmp = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        PrivateDevices = !(gate.enable && gate.nvidia.enable);
        DevicePolicy = "closed";
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectKernelLogs = true;
        ProtectControlGroups = !podman.enable;
        ProtectClock = true;
        ProtectHostname = true;
        LockPersonality = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = !podman.enable;
        NoNewPrivileges = !podman.enable;
        SystemCallArchitectures = "native";
        RestrictAddressFamilies = [
          "AF_UNIX"
          "AF_INET"
          "AF_INET6"
        ];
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

    systemd.timers.garimpo-worker = lib.mkIf sched.enable {
      description = "Scheduled trigger for garimpo-worker";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = sched.onCalendar;
        Persistent = false;
        Unit = "garimpo-worker.service";
      };
    };

    systemd.services.garimpo-worker-stop = lib.mkIf (sched.enable && sched.stopAt != null) {
      description = "Hard wall-clock stop safety net for garimpo-worker";
      serviceConfig = {
        Type = "oneshot";
        ExecStart = "${pkgs.systemd}/bin/systemctl stop garimpo-worker.service";
      };
    };

    systemd.timers.garimpo-worker-stop = lib.mkIf (sched.enable && sched.stopAt != null) {
      description = "Hard wall-clock stop timer for garimpo-worker";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = sched.stopAt;
        Persistent = false;
        Unit = "garimpo-worker-stop.service";
      };
    };

    environment.systemPackages = lib.optional (
      gate.enable && gate.installCtl && gate.inhibitFile != null
    ) ctlScript;
  };
}
