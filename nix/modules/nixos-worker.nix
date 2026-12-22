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
  workstationMode = common.resolveWorkstationMode cfg.preset (sched.enable || gate.enable);

  cgroupsFeature = "extra-experimental-features = cgroups";
  nixOptionLines = lib.splitString "\n" (lib.trim config.nix.extraOptions);
  cgroupsFeatureIsLast = lib.last nixOptionLines == cgroupsFeature;

  customGateExecutable = common.resolveCustomGateExecutable gate.command;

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
        veto time_window "time window check failed ($tz)"
      fi
      hhmm="$(TZ=":$tzdir/$tz" date +%H%M)" || veto time_window "time window check failed ($tz)"
      if [[ ! "$hhmm" =~ ^[0-9]{4}$ ]]; then
        veto time_window "time window check failed ($tz)"
      fi
      now_min=$((10#''${hhmm:0:2} * 60 + 10#''${hhmm:2:2}))
      if ${outsideCondition}; then
        tw_msg="outside time window ${gate.timeWindow.start}-${gate.timeWindow.end} $tz"
        veto time_window "$tw_msg"
      fi
    '';

  exactProcessRegex = lib.concatStringsSep "|" (map common.escapeEre gate.vetoProcesses.exact);
  patternProcessRegex = lib.concatStringsSep "|" gate.vetoProcesses.pattern;
  ignoredClientsList = lib.concatStringsSep "\n" gate.nvidia.ignoredClients;

  builtinGateScript = common.mkBuiltinGateScript {
    inherit pkgs customGateExecutable;
    inherit (gate) inhibitFile maxRootDiskPercent leaseMaxRootDiskPercent;
    name = "garimpo-availability-gate";
    extraRuntimeInputs =
      lib.optionals (gate.checkSystemdInhibit || gate.conflictUnits != [ ]) [ pkgs.systemd ]
      ++ lib.optionals (gate.vetoProcesses.exact != [ ] || gate.vetoProcesses.pattern != [ ]) [
        pkgs.procps
      ];
    checksBeforeDisk = ''
      ${lib.optionalString gate.checkSystemdInhibit ''
        inhibitors="$(systemd-inhibit --list --no-legend)" \
          || veto inhibit "systemd-inhibit check failed"
        grep_status=0
        grep -qiF -- ${lib.escapeShellArg gate.inhibitPattern} <<<"$inhibitors" || grep_status=$?
        if [ "$grep_status" -ne 1 ]; then
          veto inhibit ${lib.escapeShellArg "systemd inhibit lock matching ${gate.inhibitPattern}"}
        fi
      ''}

      ${lib.concatMapStringsSep "\n" (unit: ''
        unit_state="$(systemctl show --property=ActiveState --value \
          -- ${lib.escapeShellArg unit})" \
          || veto conflict_unit ${lib.escapeShellArg "conflict unit status unavailable: ${unit}"}
        case "$unit_state" in
          inactive | failed) ;;
          *) veto conflict_unit ${lib.escapeShellArg "conflict unit active: ${unit}"} ;;
        esac
      '') gate.conflictUnits}

      ${lib.optionalString gate.timeWindow.enable timeWindowCheck}

      ${lib.optionalString (gate.vetoProcesses.exact != [ ]) ''
        pgrep_status=0
        pgrep -xi -- ${lib.escapeShellArg exactProcessRegex} >/dev/null || pgrep_status=$?
        if [ "$pgrep_status" -ne 1 ]; then
          veto process "veto process active"
        fi
      ''}

      ${lib.optionalString (gate.vetoProcesses.pattern != [ ]) ''
        pgrep_status=0
        pgrep -fi -- ${lib.escapeShellArg patternProcessRegex} >/dev/null || pgrep_status=$?
        if [ "$pgrep_status" -ne 1 ]; then
          veto process "veto process active"
        fi
      ''}

      ${lib.optionalString gate.nvidia.enable ''
        nvidia_smi=${lib.escapeShellArg gate.nvidia.nvidiaSmiPath}
        if [ ! -x "$nvidia_smi" ]; then
          veto gpu "NVIDIA GPU status unavailable"
        fi
        gpu_utils="$("$nvidia_smi" --query-gpu=utilization.gpu \
          --format=csv,noheader,nounits)" || veto gpu "NVIDIA GPU status unavailable"
        if [ -z "$gpu_utils" ]; then
          veto gpu "NVIDIA GPU status unavailable"
        fi
        while IFS= read -r util; do
          util="$(printf '%s' "$util" | tr -d '[:space:]')"
          if [[ ! "$util" =~ ^[0-9]+$ ]]; then
            veto gpu "NVIDIA GPU status unavailable"
          fi
          if [ "$util" -gt ${toString gate.nvidia.maxUtilizationPercent} ]; then
            gpu_msg="NVIDIA GPU busy (''${util}%,"
            gpu_msg="$gpu_msg limit ${toString gate.nvidia.maxUtilizationPercent}%)"
            veto gpu "$gpu_msg"
          fi
        done <<<"$gpu_utils"

        compute_apps="$("$nvidia_smi" --query-compute-apps=pid \
          --format=csv,noheader | tr -d '[:space:]')" || veto gpu "NVIDIA GPU status unavailable"
        if [ -n "$compute_apps" ]; then
          veto gpu "NVIDIA GPU compute workload active"
        fi

        pmon_out="$("$nvidia_smi" pmon -c 1)" || veto gpu "NVIDIA GPU status unavailable"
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
        ' <<<"$pmon_out" || veto gpu "NVIDIA GPU client active"
      ''}
    '';
    checksAfterDisk = lib.optionalString (gate.minAvailableMemoryGiB != null) ''
      mem_avail_kib="$(awk '/^MemAvailable:/ { print $2; exit }' /proc/meminfo)" || mem_avail_kib=""
      min_kib=$((${toString gate.minAvailableMemoryGiB} * 1024 * 1024))
      if [[ ! "$mem_avail_kib" =~ ^[0-9]+$ ]]; then
        veto memory "available memory unavailable"
      fi
      if [ "$mem_avail_kib" -lt "$min_kib" ]; then
        mem_avail_gib=$((mem_avail_kib / 1024 / 1024))
        mem_msg="available memory ''${mem_avail_gib} GiB,"
        mem_msg="$mem_msg minimum ${toString gate.minAvailableMemoryGiB} GiB"
        veto memory "$mem_msg"
      fi
    '';
  };

  gatePath = common.resolveGatePath {
    inherit (gate) enable;
    inherit hasBuiltinGateChecks customGateExecutable builtinGateScript;
  };

  launcherScript = common.mkLauncherScript {
    inherit pkgs cfg gatePath;
    name = "garimpo-worker-launch";
    stateDir = {
      literal = cfg.stateDir;
    };
    tokenMode = "systemd-credentials";
    pauseFileExpr = lib.escapeShellArg pauseFile;
    extraWorkerArgs =
      lib.optionals nixDaemon [
        "--nix-daemon-cgroup"
        nixDaemonCgroup
      ]
      ++ lib.optionals batch.enable batchUnits.workerArgs;
  };

  inherit (cfg) batch;
  authFile = batch.registryAuthFile;
  awayMillicores = cfg.ownerBudgets.away.cores * 1000;
  fitsAwayBudget = batch.maxMemoryMiB <= awayMemoryMiB && batch.maxCpuMillicores <= awayMillicores;
  batchUnits = import ./nixos-batch.nix { inherit lib pkgs cfg; };
  hasSubIds = podman.enable || batch.enable;

  budgeted = common.isBudgeted cfg;
  nixDaemon = cfg.nixDaemon.enable;
  nixDaemonSocket = "/run/garimpo-nix-daemon/socket";
  nixDaemonCgroup = "/sys/fs/cgroup/garimpo.slice/garimpo-worker.slice/garimpo-nix-daemon.service";
  awayMemoryMiB = cfg.ownerBudgets.away.memoryMiB;
  pauseDir = "/run/garimpo-worker";
  pauseFile = "${pauseDir}/pause";

  logindOwnerActive = pkgs.writeShellApplication {
    name = "garimpo-owner-active";
    runtimeInputs = [
      pkgs.jq
      pkgs.systemd
    ];
    text = ''
      list="$(loginctl list-sessions --json=short)" || exit 2
      sessions="$(jq -r '.[].session' <<<"$list")" || exit 2
      while IFS= read -r session; do
        [ -n "$session" ] || continue
        class="" seat="" tty="" state="" idle="" locked=""
        properties="$(loginctl show-session "$session" --property=Class --property=Seat \
          --property=TTY --property=State --property=IdleHint --property=LockedHint)" || exit 2
        while IFS='=' read -r key value; do
          case "$key" in
            Class) class="$value" ;;
            Seat) seat="$value" ;;
            TTY) tty="$value" ;;
            State) state="$value" ;;
            IdleHint) idle="$value" ;;
            LockedHint) locked="$value" ;;
          esac
        done <<<"$properties"
        case "$class" in
          user | user-early | user-light | user-early-light) ;;
          *) continue ;;
        esac
        if [ "$state" = "closing" ] || [ -z "$seat$tty" ]; then
          continue
        fi
        if [ "$idle" != "yes" ] && [ "$locked" != "yes" ]; then
          exit 0
        fi
      done <<<"$sessions"
      exit 1
    '';
  };

  ctlScript = common.mkCtlScript {
    inherit pkgs;
    inherit (gate) inhibitFile;
    gatePath = if gate.enable then gatePath else null;
    runtimeInputs = [ pkgs.systemd ];
    pauseFileExpr = lib.escapeShellArg pauseFile;
    startIfStopped = lib.optionalString (!sched.enable) ''
      if ! systemctl is-active --quiet garimpo-worker.service; then
        systemctl start garimpo-worker.service
      fi
    '';
    showService = "systemctl status garimpo-worker.service --no-pager || true";
  };

  tasksMaxType = lib.types.nullOr (
    lib.types.either lib.types.ints.positive (lib.types.enum [ "infinity" ])
  );

  loadCredentials = lib.optional (cfg.tokenFile != null) "token:${cfg.tokenFile}";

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
      defaultName = config.networking.hostName;
      defaultOwnerActiveCommand = if budgeted then logindOwnerActive else null;
      defaultOwnerActiveText = ''
        With `ownerBudgets.away`, a script that asks logind: the owner is away when every
        session with a seat or a terminal is idle or locked.
      '';
      nixDaemonDescription = ''
        Run a second Nix daemon, garimpo-nix-daemon.service, that only the worker
        can use. Its builds run at the worker's CPU and IO priority and inside the
        limits of garimpo-worker.slice. The host's own daemon keeps its settings,
        and the worker can't reach it. Both daemons use the same store.
      '';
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
          Also turn on the cgroups experimental feature and run each Nix build in
          its own cgroup. Set nix.settings.use-cgroups to false to turn off the
          per-build cgroups.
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

      batch = {
        enable = lib.mkEnableOption ''
          a batch lane for fuzz and mutation runs. Each run is a rootless Podman
          container of garimpo-batch.service, with no network. The name of the
          worker is the capacity unit that a schedule or a slot names. The run
          counts against the budget that applies, like a build
        '';

        images = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          default = [ ];
          example = [ "ghcr.io/lorenzolfm/garimpo-mutants:main" ];
          description = ''
            Images, with a tag, that garimpo-batch-images.service keeps up to date.
            A run only uses an image that is already here.
          '';
        };

        imagesCalendar = lib.mkOption {
          type = lib.types.str;
          default = "hourly";
          description = ''
            Systemd OnCalendar expression that looks for new images. The images are
            also looked up each time the worker starts.
          '';
        };

        registryAuthFile = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = null;
          example = "/run/secrets/garimpo-registry-auth";
          description = ''
            Host path of a containers auth.json that can pull `images`. Only
            garimpo-batch-images.service gets it. The worker and the runs don't.
          '';
        };

        stateDir = lib.mkOption {
          type = lib.types.str;
          default = "/var/lib/garimpo-batch";
          description = "Directory for the images, corpora and reports of batch runs.";
        };

        maxCpuMillicores = lib.mkOption {
          type = lib.types.ints.positive;
          default = if budgeted then cfg.ownerBudgets.away.cores * 1000 else 1000;
          defaultText = lib.literalExpression "ownerBudgets.away.cores * 1000";
          description = "Largest CPU request of one batch run.";
        };

        maxMemoryMiB = lib.mkOption {
          type = lib.types.ints.positive;
          default = if budgeted then awayMemoryMiB else 1024;
          defaultText = lib.literalExpression "ownerBudgets.away.memoryMiB";
          description = "Largest memory request of one batch run.";
        };
      };

      resources = {
        cpuWeight = lib.mkOption {
          type = lib.types.either (lib.types.ints.between 1 10000) (lib.types.enum [ "idle" ]);
          default =
            if budgeted then
              "idle"
            else if workstationMode then
              10
            else
              100;
          defaultText = lib.literalExpression ''
            if ownerBudgets.away != null then "idle" else if workstationMode then 10 else 100
          '';
          description = ''
            cgroup v2 CPUWeight for garimpo.slice and garimpo-worker.slice (100 for
            dedicated hosts, 10 when schedule or availabilityGate is enabled).
            "idle" gives CI a weight of 3 against 100 for the owner's programs, and
            they preempt it at once. workstationMode follows preset when set.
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
            cgroup v2 IOWeight for garimpo.slice and garimpo-worker.slice (100 for
            dedicated hosts, 10 when schedule or availabilityGate is enabled). The
            kernel uses it only with the bfq scheduler or with io.cost. workstationMode
            follows preset when set.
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
          default = if budgeted then "${toString awayMemoryMiB}M" else "8G";
          defaultText = lib.literalExpression ''
            if ownerBudgets.away != null then "''${ownerBudgets.away.memoryMiB}M" else "8G"
          '';
          example = "24G";
          description = "cgroup v2 MemoryHigh soft throttling threshold.";
        };

        memoryMax = lib.mkOption {
          type = lib.types.nullOr lib.types.str;
          default = if budgeted then "${toString (awayMemoryMiB * 5 / 4)}M" else "12G";
          defaultText = lib.literalExpression ''
            if ownerBudgets.away != null then "5/4 of ownerBudgets.away.memoryMiB" else "12G"
          '';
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
          default = if nixDaemon then 32768 else 4096;
          defaultText = lib.literalExpression "if nixDaemon.enable then 32768 else 4096";
          description = "cgroup v2 TasksMax ceiling for garimpo-worker.slice.";
        };
      };

      availabilityGate =
        (common.sharedGateOptions {
          enableDescription = "fail-closed local availability gate hook";
          maxRootDiskPercentExample = 75;
          intervalSecondsDefault = if gate.nvidia.enable then 15 else 5;
          intervalSecondsDefaultText = lib.literalExpression ''
            if availabilityGate.nvidia.enable then 15 else 5
          '';
        })
        // {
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

          installCtl = lib.mkOption {
            type = lib.types.bool;
            default = true;
            description = ''
              Install garimpo-worker-ctl, which pauses and resumes the worker, when
              the gate or ownerBudgets.away is set.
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
    nix.settings = lib.mkMerge [
      (common.cacheSettings cfg)
      (common.nixGcSettings cfg)
      (lib.mkIf cfg.enableNix {
        use-cgroups = lib.mkDefault cgroupsFeatureIsLast;
      })
    ];
    nix.extraOptions = lib.mkIf cfg.enableNix (lib.mkOrder 2000 cgroupsFeature);
    services.garimpo-worker = lib.mkMerge [
      (common.sharedPresetConfig cfg)
      (common.sharedNixGcDefaults cfg)
      {
        availabilityGate.leaseMaxRootDiskPercent = lib.mkIf (gate.maxRootDiskPercent != null) (
          lib.mkDefault (common.defaultLeaseDiskPercent gate.maxRootDiskPercent)
        );
      }
      (lib.mkIf (cfg.preset == "dedicated") {
        schedule.enable = lib.mkDefault false;
      })
      (lib.mkIf (cfg.preset == "workstation") {
        schedule.enable = lib.mkDefault false;
      })
    ];

    assertions = sharedAssertions ++ [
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
        assertion =
          let
            budget = "${toString awayMemoryMiB}M";
          in
          !(budgeted && nixDaemon)
          || res.memoryMax == null
          || !common.isSystemdSize res.memoryMax
          || common.systemdSizeLeq budget res.memoryMax;
        message = ''
          services.garimpo-worker.resources.memoryMax must hold
          ownerBudgets.away.memoryMiB, because builds run inside it.
        '';
      }
      {
        assertion = !nixDaemon || config.nix.enable;
        message = "services.garimpo-worker.nixDaemon.enable needs nix.enable.";
      }
      {
        assertion = res.memorySwapMax == null || common.isSystemdSize res.memorySwapMax;
        message = ''
          services.garimpo-worker.resources.memorySwapMax must be a valid
          systemd memory limit (e.g. "0", "4G", "infinity").
        '';
      }
      {
        assertion = !batch.enable || budgeted;
        message = ''
          services.garimpo-worker.batch.enable needs ownerBudgets.away, which
          limits what batch runs can take.
        '';
      }
      {
        assertion = !(batch.enable && podman.enable);
        message = ''
          services.garimpo-worker.batch.enable runs Podman in its own unit.
          Turn off rootlessPodman.enable, which relaxes the worker's unit.
        '';
      }
      {
        assertion = !batch.enable || !budgeted || fitsAwayBudget;
        message = ''
          services.garimpo-worker.batch.maxMemoryMiB and maxCpuMillicores must
          fit ownerBudgets.away. A larger run would never start.
        '';
      }
      {
        assertion =
          !batch.enable
          || (
            common.isNonRootHostPath batch.stateDir
            && !isSandboxHiddenPath batch.stateDir
            && !common.isUnderDir cfg.stateDir batch.stateDir
            && !common.isUnderDir batch.stateDir cfg.stateDir
          );
        message = ''
          services.garimpo-worker.batch.stateDir must be an absolute host path
          outside stateDir, /home, /root, /tmp, and /var/tmp.
        '';
      }
      {
        assertion =
          !batch.enable
          || lib.all (
            image: builtins.match "[a-z0-9][A-Za-z0-9._:/-]*:[A-Za-z0-9._-]+" image != null
          ) batch.images;
        message = ''
          services.garimpo-worker.batch.images must hold image names with a tag,
          like "ghcr.io/lorenzolfm/garimpo-mutants:main".
        '';
      }
      {
        assertion = !batch.enable || authFile == null || common.isSecretPath authFile;
        message = ''
          services.garimpo-worker.batch.registryAuthFile must be a host path
          outside /nix/store.
        '';
      }
      {
        assertion =
          !hasSubIds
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
          !hasSubIds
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

    users.groups = lib.mkMerge [
      (lib.mkIf (cfg.createUser && isNonRootUser cfg.group) { ${cfg.group} = { }; })
      (lib.mkIf batch.enable batchUnits.groups)
    ];

    users.users = lib.mkIf (cfg.createUser && isNonRootUser cfg.user) {
      ${cfg.user} = {
        isSystemUser = true;
        inherit (cfg) group;
        home = cfg.stateDir;
        createHome = true;
        description = "garimpo CI and fuzzing worker";
      }
      // lib.optionalAttrs hasSubIds {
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
      slices.garimpo = {
        description = "Slice for everything garimpo runs";
        sliceConfig = {
          CPUWeight = res.cpuWeight;
          IOWeight = res.ioWeight;
        };
      };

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
      ++ [ "d ${pauseDir} 0755 ${if cfg.owner == null then "root" else cfg.owner} root -" ]
      ++ lib.optionals batch.enable batchUnits.tmpfilesRules;

      sockets.garimpo-batch = lib.mkIf batch.enable batchUnits.sockets.garimpo-batch;

      sockets.garimpo-nix-daemon = lib.mkIf nixDaemon {
        description = "Socket of the Nix daemon that builds for garimpo-worker";
        wantedBy = [ "sockets.target" ];
        listenStreams = [ nixDaemonSocket ];
        socketConfig = {
          SocketUser = cfg.user;
          SocketGroup = cfg.group;
          SocketMode = "0600";
          FileDescriptorName = "nix-daemon.socket";
          DirectoryMode = "0755";
        };
      };

      services = {
        garimpo-batch = lib.mkIf batch.enable batchUnits.services.garimpo-batch;
        garimpo-batch-images = lib.mkIf batch.enable batchUnits.services.garimpo-batch-images;

        garimpo-nix-daemon = lib.mkIf nixDaemon {
          description = "Nix daemon that builds for garimpo-worker";
          requires = [ "garimpo-nix-daemon.socket" ];
          after = [ "garimpo-nix-daemon.socket" ];
          path = [
            config.nix.package
            config.programs.ssh.package
          ];
          environment = {
            CURL_CA_BUNDLE = config.security.pki.caBundle;
          }
          // config.networking.proxy.envVars;
          restartTriggers = [ config.environment.etc."nix/nix.conf".source ];
          unitConfig.RequiresMountsFor = [
            "/nix/store"
            "/nix/var/nix/db"
          ];
          serviceConfig = {
            ExecStart = "@${config.nix.package}/bin/nix-daemon nix-daemon --daemon";
            Slice = "garimpo-worker.slice";
            Delegate = true;
            KillMode = "process";
            OOMPolicy = "continue";
            OOMScoreAdjust = res.oomScoreAdjust;
            LimitNOFILE = 1048576;
            TasksMax = "infinity";
            Nice = res.nice;
            CPUSchedulingPolicy = res.cpuSchedulingPolicy;
            IOSchedulingClass = res.ioSchedulingClass;
          };
        };

        garimpo-worker = {
          description = "garimpo CI and fuzzing worker";
          after = [
            "network-online.target"
          ]
          ++ lib.optional nixDaemon "garimpo-nix-daemon.socket"
          ++ lib.optional batch.enable "garimpo-batch.socket"
          ++ lib.optional (config.services.tailscale.enable or false) "tailscaled.service";
          wants = [
            "network-online.target"
          ]
          ++ lib.optional nixDaemon "garimpo-nix-daemon.socket"
          ++ lib.optional batch.enable "garimpo-batch.socket"
          ++ lib.optional (batch.enable && batch.images != [ ]) "garimpo-batch-images.service";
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
          // lib.optionalAttrs nixDaemon {
            NIX_REMOTE = "unix://${nixDaemonSocket}";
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
            ++ lib.optional batch.enable batchUnits.dataDir
            ++ lib.optional (cfg.enableNix && !nixDaemon) "-/nix/var/nix/daemon-socket";
            InaccessiblePaths = [
              "-/var/lib/sops-nix"
              "-/run/docker.sock"
            ]
            ++ lib.optional nixDaemon "-/nix/var/nix/daemon-socket";
          }
          // lib.optionalAttrs budgeted {
            OOMPolicy = "continue";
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
          // lib.optionalAttrs (gatePath != null && sched.enable) {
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

        garimpo-worker-stop = lib.mkIf (sched.enable && sched.stopAt != null) {
          description = "Hard wall-clock stop safety net for garimpo-worker";
          serviceConfig = {
            Type = "oneshot";
            ExecStart = "${pkgs.systemd}/bin/systemctl stop garimpo-worker.service";
          };
        };
      };

      timers = {
        garimpo-batch-images = lib.mkIf batch.enable batchUnits.timers.garimpo-batch-images;

        garimpo-worker = lib.mkIf (sched.enable || gate.enable) {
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

        garimpo-worker-stop = lib.mkIf (sched.enable && sched.stopAt != null) {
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
    };

    environment.systemPackages = lib.mkIf (gate.installCtl && (gate.enable || budgeted)) [
      ctlScript
    ];
  };
}
