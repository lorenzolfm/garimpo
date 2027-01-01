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

  isHttpOrigin = matches "https?://[^/?#@[:space:]]+/?";

  isInterfaceName = value: isSafeIdentifier value && builtins.stringLength value <= 15;

  isIpLiteral = matches "[0-9A-Fa-f:.]+";

  isConcreteBindAddress = addr: isIpLiteral addr && addr != "0.0.0.0" && addr != "::";

  cacheName = "[a-z0-9]+([._-][a-z0-9]+)*";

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

  pressureSignals = {
    memoryAvailableMiB = {
      flag = "memory-available-mib";
      hold = 4096;
      shed = 2048;
      description = "Memory available on the machine in MiB.";
    };
    diskUsedPercent = {
      flag = "disk-used-percent";
      hold = 80;
      shed = 85;
      description = "Used percent of the fuller disk of the Nix store and the state directory.";
    };
    cpuStallPercent = {
      flag = "cpu-stall-percent";
      hold = 50;
      shed = 80;
      description = "Percent of 10 s in which a program outside CI waited for the CPU (Linux).";
    };
    memoryStallPercent = {
      flag = "memory-stall-percent";
      hold = 5;
      shed = 10;
      description = "Percent of 10 s in which every task waited for memory (Linux).";
    };
    ioStallPercent = {
      flag = "io-stall-percent";
      hold = 20;
      shed = 40;
      description = "Percent of 10 s in which every task in a CI cgroup waited for IO (Linux).";
    };
    loadPercent = {
      flag = "load-percent";
      hold = 150;
      shed = 250;
      description = "Load average of 1 minute as a percent of the cores (macOS).";
    };
  };

  isBudgeted = cfg: cfg.ownerBudgets.away != null;

  sharedOptions =
    {
      self,
      pkgs,
      cfg,
      defaultName,
      defaultOwnerActiveCommand ? null,
      defaultOwnerActiveText,
      nixDaemonDescription,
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
          root disk ceiling. Set ownerBudgets on a workstation so that it takes
          less work while its owner uses it, instead of none. null keeps every
          option at its plain default.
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

      caches = lib.mkOption {
        type = lib.types.listOf (
          lib.types.submodule {
            options = {
              url = lib.mkOption {
                type = lib.types.strMatching "https?://[^/?#@[:space:]]+/cache/${cacheName}";
                description = "Garimpo cache URL reachable by the Nix daemon.";
              };
              publicKey = lib.mkOption {
                type = lib.types.strMatching "${cacheName}:[A-Za-z0-9+/]{43}=";
                description = "Public signing key from garimpo admin cache public-key.";
              };
            };
          }
        );
        default = [ ];
        description = ''
          Signed Garimpo caches to trust on the worker host. When non-empty,
          also sets nix.settings.narinfo-cache-negative-ttl = 0 and
          nix.settings.fallback = true with lib.mkDefault so unprivileged
          workers do not inherit stale negative narinfo caches from nix-daemon.
        '';
      };

      serverUrl = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "https://garimpo.tail174781.ts.net";
        description = "Base URL of the garimpo control-plane server.";
      };

      cacheUrl = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "https://cache.tail174781.ts.net";
        description = ''
          Optional HTTP(S) origin override (scheme and host[:port], without path,
          credentials, query, or fragment) for leased binary cache and served
          machine cache URLs. Use on off-cluster workers that cannot resolve the
          cluster-internal cache address.
        '';
      };

      bindInterface = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "utun4";
        description = ''
          Optional network interface name to bind outbound gRPC sockets to
          (IP_BOUND_IF on macOS, SO_BINDTODEVICE on Linux). Fails closed when
          unavailable. Can also be supplied at runtime via
          GARIMPO_WORKER_BIND_INTERFACE.
        '';
      };

      bindAddress = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "100.64.0.10";
        description = ''
          Optional local IPv4 or IPv6 address to bind outbound gRPC sockets to.
          Fails closed when unavailable or mismatched in address family. Can also
          be supplied at runtime via GARIMPO_WORKER_BIND_ADDRESS.
        '';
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
        description = ''
          Capability labels advertised by this worker. The label "deploy" reserves
          it for steps with secrets.
        '';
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

      ownerBudgets = {
        away = lib.mkOption {
          type = lib.types.nullOr (
            lib.types.submodule {
              options = {
                cores = lib.mkOption {
                  type = lib.types.ints.positive;
                  description = "Cores that builds can use.";
                };
                memoryMiB = lib.mkOption {
                  type = lib.types.ints.positive;
                  description = "Memory in MiB that builds can use.";
                };
                maxJobs = lib.mkOption {
                  type = lib.types.nullOr lib.types.ints.positive;
                  default = null;
                  description = "Most builds at a time. null keeps the worker's default.";
                };
              };
            }
          );
          default = null;
          example = {
            cores = 24;
            memoryMiB = 40960;
            maxJobs = 4;
          };
          description = ''
            What builds can use while the owner is away. null keeps the worker's
            on-or-off gate. With a budget, the availability gate keeps only the
            hard vetoes by default (a pause, a process, a unit, the GPU), and
            ownerBudgets.present and pressure replace the checks for the disk
            and for the owner's idle time. You can still set those checks.
          '';
        };

        present = {
          cores = lib.mkOption {
            type = lib.types.ints.unsigned;
            default = 0;
            description = ''
              Cores that builds can use while the owner is present. 0, with
              memoryMiB = 0, takes no jobs then.
            '';
          };

          memoryMiB = lib.mkOption {
            type = lib.types.ints.unsigned;
            default = 0;
            description = "Memory in MiB that builds can use while the owner is present.";
          };

          maxJobs = lib.mkOption {
            type = lib.types.nullOr lib.types.ints.positive;
            default = null;
            description = ''
              Most builds at a time while the owner is present. null uses the
              limit of the away budget.
            '';
          };
        };
      };

      pressure = lib.mapAttrs (
        _: signal:
        lib.mkOption {
          type = lib.types.nullOr (
            lib.types.submodule {
              options = {
                hold = lib.mkOption {
                  type = lib.types.ints.positive;
                  description = "The worker takes no new job from this value.";
                };
                shed = lib.mkOption {
                  type = lib.types.ints.positive;
                  description = "The worker gives back one job at a time from this value.";
                };
              };
            }
          );
          default = null;
          description = ''
            ${signal.description} null keeps the worker's limits, which are
            ${toString signal.hold} to hold and ${toString signal.shed} to shed.
            Needs ownerBudgets.away.
          '';
        }
      ) pressureSignals;

      ownerActiveCommand = lib.mkOption {
        type = lib.types.nullOr (
          lib.types.either lib.types.package (lib.types.either lib.types.path lib.types.str)
        );
        default = defaultOwnerActiveCommand;
        defaultText = lib.literalMD defaultOwnerActiveText;
        description = ''
          Program that says if the owner uses the machine: exit 0 when they do,
          1 when they are away. Any other result counts as present.
        '';
      };

      owner = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "alice";
        description = ''
          User who can pause and resume the worker with garimpo-worker-ctl
          without root. null leaves that to root.
        '';
      };

      nixDaemon.enable = lib.mkOption {
        type = lib.types.bool;
        default = isBudgeted cfg && cfg.enableNix;
        defaultText = lib.literalExpression "ownerBudgets.away != null && enableNix";
        description = nixDaemonDescription;
      };

      nixGc = {
        enable = lib.mkOption {
          type = lib.types.bool;
          default = true;
          description = ''
            Configure bounded Nix store garbage collection (nix.settings min-free
            and max-free, plus worker-triggered nix-store --gc before the disk
            limit is near). Only unreachable store paths are collected; profiles
            and garbage-collector roots are never deleted.
          '';
        };

        minFreeGiB = lib.mkOption {
          type = lib.types.nullOr lib.types.ints.positive;
          default = 16;
          description = ''
            Minimum free space in GiB before nix-daemon runs automatic garbage
            collection during builds (nix.settings.min-free).
          '';
        };

        maxFreeGiB = lib.mkOption {
          type = lib.types.nullOr lib.types.ints.positive;
          default = 48;
          description = ''
            Target free space in GiB for nix-daemon automatic garbage collection
            (nix.settings.max-free).
          '';
        };

        triggerDiskPercent = lib.mkOption {
          type = lib.types.nullOr (lib.types.ints.between 2 99);
          default = null;
          description = ''
            Root/store disk usage percent at which garimpo-worker runs
            nix-store --gc --max-freed between jobs. Defaults to 5 points below
            availabilityGate.leaseMaxRootDiskPercent when the disk gate is enabled.
          '';
        };

        targetDiskPercent = lib.mkOption {
          type = lib.types.nullOr (lib.types.ints.between 1 99);
          default = null;
          description = ''
            Target disk usage percent for worker-triggered nix-store --gc.
            Defaults to 5 points below nixGc.triggerDiskPercent.
          '';
        };
      };
    };

  cacheSettings =
    cfg:
    assert lib.assertMsg (builtins.isAttrs cfg) "cacheSettings: cfg must be an attrset";
    let
      hasCaches =
        let
          cachesIsList = builtins.isList cfg.caches;
        in
        assert lib.assertMsg cachesIsList "cacheSettings: cfg.caches must be a list";
        cfg.caches != [ ];
    in
    lib.mkIf hasCaches {
      extra-substituters = map (cache: cache.url) cfg.caches;
      extra-trusted-public-keys = map (cache: cache.publicKey) cfg.caches;
      narinfo-cache-negative-ttl = lib.mkDefault 0;
      fallback = lib.mkDefault true;
    };

  nixGcSettings =
    cfg:
    lib.mkIf (cfg.enableNix && cfg.nixGc.enable) (
      lib.optionalAttrs (cfg.nixGc.minFreeGiB != null) {
        min-free = lib.mkDefault (cfg.nixGc.minFreeGiB * 1024 * 1024 * 1024);
      }
      // lib.optionalAttrs (cfg.nixGc.maxFreeGiB != null) {
        max-free = lib.mkDefault (cfg.nixGc.maxFreeGiB * 1024 * 1024 * 1024);
      }
    );

  defaultLeaseDiskPercent =
    maxRootDiskPercent:
    if maxRootDiskPercent == null then
      null
    else if maxRootDiskPercent > 5 then
      maxRootDiskPercent - 5
    else if maxRootDiskPercent > 1 then
      maxRootDiskPercent - 1
    else
      null;

  defaultNixGcTriggerPercent =
    cfg:
    let
      gate = cfg.availabilityGate;
      limits = cfg.pressure.diskUsedPercent;
      diskHold = if limits == null then null else limits.hold;
    in
    if isBudgeted cfg && diskHold != null then
      if diskHold > 6 then diskHold - 5 else null
    else if gate.enable && gate.leaseMaxRootDiskPercent != null then
      if gate.leaseMaxRootDiskPercent > 5 then
        gate.leaseMaxRootDiskPercent - 5
      else if gate.leaseMaxRootDiskPercent > 2 then
        gate.leaseMaxRootDiskPercent - 1
      else
        null
    else
      75;

  defaultNixGcTargetPercent =
    triggerDiskPercent:
    if triggerDiskPercent == null then
      null
    else if triggerDiskPercent > 5 then
      triggerDiskPercent - 5
    else if triggerDiskPercent > 1 then
      triggerDiskPercent - 1
    else
      null;

  sharedNixGcDefaults =
    cfg:
    let
      trigger = defaultNixGcTriggerPercent cfg;
      target = defaultNixGcTargetPercent cfg.nixGc.triggerDiskPercent;
    in
    {
      nixGc = {
        triggerDiskPercent = lib.mkIf (trigger != null) (lib.mkDefault trigger);
        targetDiskPercent = lib.mkIf (target != null) (lib.mkDefault target);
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
          maxRootDiskPercent = lib.mkIf (!isBudgeted cfg) (lib.mkDefault 85);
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
        assertion = lib.all (
          cache:
          let
            name = builtins.baseNameOf cache.url;
          in
          builtins.stringLength name <= 64 && lib.hasPrefix "${name}:" cache.publicKey
        ) cfg.caches;
        message = "Garimpo cache names must match the public key and be at most 64 bytes.";
      }
      {
        assertion = cfg.serverUrl != null && isHttpUrl cfg.serverUrl;
        message = ''
          services.garimpo-worker.serverUrl must be an http:// or https:// URL
          without whitespace.
        '';
      }
      {
        assertion = cfg.cacheUrl == null || isHttpOrigin cfg.cacheUrl;
        message = ''
          services.garimpo-worker.cacheUrl must be an http:// or https:// origin
          without credentials, path, query, or fragment.
        '';
      }
      {
        assertion = cfg.bindInterface == null || isInterfaceName cfg.bindInterface;
        message = ''
          services.garimpo-worker.bindInterface must be 1..=15 ASCII characters
          matching [A-Za-z0-9_][A-Za-z0-9._-]*.
        '';
      }
      {
        assertion = cfg.bindAddress == null || isConcreteBindAddress cfg.bindAddress;
        message = ''
          services.garimpo-worker.bindAddress must be a concrete local IPv4 or
          IPv6 address (not 0.0.0.0 or ::).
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
        assertion = !(lib.elem "deploy" cfg.labels) || cfg.caches == [ ];
        message = ''
          services.garimpo-worker.caches must be empty on a worker with the label
          "deploy", which builds with cache.nixos.org only.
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
        assertion =
          let
            inherit (cfg.ownerBudgets) away present;
            isZero = present.cores == 0 && present.memoryMiB == 0;
            isShare = present.cores > 0 && present.memoryMiB > 0;
            fits = present.cores <= away.cores && present.memoryMiB <= away.memoryMiB;
          in
          if away == null then isZero else fits && (isShare || (isZero && present.maxJobs == null));
        message = ''
          services.garimpo-worker.ownerBudgets.present must set both cores and
          memoryMiB or neither, and must not be larger than ownerBudgets.away.
        '';
      }
      {
        assertion = lib.all (
          name:
          let
            limits = cfg.pressure.${name};
            worseWhenLow = name == "memoryAvailableMiB";
            ordered = if worseWhenLow then limits.shed < limits.hold else limits.hold < limits.shed;
          in
          limits == null || (isBudgeted cfg && ordered)
        ) (builtins.attrNames pressureSignals);
        message = ''
          services.garimpo-worker.pressure needs ownerBudgets.away, and each
          signal must reach its hold limit before its shed limit.
        '';
      }
      {
        assertion = cfg.owner == null || isUnixName cfg.owner;
        message = "services.garimpo-worker.owner must be a valid Unix user name.";
      }
      {
        assertion =
          let
            command = resolveCustomGateExecutable cfg.ownerActiveCommand;
          in
          command == null || isNonRootHostPath command;
        message = ''
          services.garimpo-worker.ownerActiveCommand must resolve to a non-root
          absolute path.
        '';
      }
      {
        assertion = !cfg.nixDaemon.enable || (cfg.enableNix && !(cfg.environment ? NIX_REMOTE));
        message = ''
          services.garimpo-worker.nixDaemon.enable needs enableNix, and sets
          NIX_REMOTE itself.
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
        assertion =
          !cfg.nixGc.enable
          || cfg.nixGc.minFreeGiB == null
          || cfg.nixGc.maxFreeGiB == null
          || cfg.nixGc.minFreeGiB < cfg.nixGc.maxFreeGiB;
        message = ''
          services.garimpo-worker.nixGc.minFreeGiB must be strictly less than
          nixGc.maxFreeGiB.
        '';
      }
      {
        assertion =
          let
            gc = cfg.nixGc;
            ok = gc.triggerDiskPercent != null && gc.targetDiskPercent < gc.triggerDiskPercent;
          in
          !gc.enable || gc.targetDiskPercent == null || ok;
        message = ''
          services.garimpo-worker.nixGc.targetDiskPercent requires a larger
          nixGc.triggerDiskPercent.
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

      leaseMaxRootDiskPercent = lib.mkOption {
        type = lib.types.nullOr (lib.types.ints.between 1 99);
        default = null;
        description = ''
          Maximum root filesystem usage percent allowed when leasing a new job.
          Defaults to 5 percentage points below maxRootDiskPercent (e.g. 80% for
          an 85% stop limit) so builds have headroom to finish without tripping
          the running stop limit.
        '';
      };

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
      {
        assertion =
          let
            stop = gate.maxRootDiskPercent;
            lease = gate.leaseMaxRootDiskPercent;
            ok = stop != null && lease < stop;
          in
          !gate.enable || lease == null || ok;
        message = ''
          services.garimpo-worker.availabilityGate.leaseMaxRootDiskPercent must
          be strictly less than availabilityGate.maxRootDiskPercent.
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
      leaseMaxRootDiskPercent ? null,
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
      leaseMaxRootDiskPercent == null
      || (
        isDiskPercent leaseMaxRootDiskPercent
        && maxRootDiskPercent != null
        && leaseMaxRootDiskPercent < maxRootDiskPercent
      )
    ) "mkBuiltinGateScript: leaseMaxRootDiskPercent must be null or < maxRootDiskPercent";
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
        veto() {
          if [ "''${GARIMPO_GATE_STRUCTURED:-}" = "1" ]; then
            printf '%s\t%s\n' "$1" "$2" >&2
          else
            printf '%s\n' "$2" >&2
          fi
          exit 1
        }

        ${lib.optionalString (inhibitFile != null) ''
          if [ -e ${lib.escapeShellArg inhibitFile} ]; then
            veto inhibit ${lib.escapeShellArg "inhibit file present: ${inhibitFile}"}
          fi
        ''}

        ${checksBeforeDisk}

        ${lib.optionalString (maxRootDiskPercent != null) ''
          disk_pct="$(df --output=pcent / | tail -n1 | tr -dc '0-9')" || disk_pct=""
          if [[ ! "$disk_pct" =~ ^[0-9]+$ ]]; then
            veto disk "root disk usage unavailable"
          fi
          if [ "$disk_pct" -ge ${toString maxRootDiskPercent} ]; then
            veto disk "root disk at ''${disk_pct}%, limit ${toString maxRootDiskPercent}%"
          fi
          ${lib.optionalString (leaseMaxRootDiskPercent != null) ''
            if [ "''${GARIMPO_GATE_MODE:-lease}" != "running" ] \
              && [ "$disk_pct" -ge ${toString leaseMaxRootDiskPercent} ]; then
              disk_msg="root disk at ''${disk_pct}%, lease limit"
              disk_msg="$disk_msg ${toString leaseMaxRootDiskPercent}%"
              disk_msg="$disk_msg (stop limit ${toString maxRootDiskPercent}%)"
              veto disk "$disk_msg"
            fi
          ''}
        ''}

        ${checksAfterDisk}

        ${lib.optionalString (customGateExecutable != null) ''
          exec ${lib.escapeShellArg customGateExecutable}
        ''}

        exit 0
      '';
    };

  budgetArgs =
    cfg:
    let
      inherit (cfg.ownerBudgets) away present;
      flag = name: value: [
        name
        (toString value)
      ];
      optionalFlag = name: value: lib.optionals (value != null) (flag name value);
      pressureFlag =
        name: signal:
        let
          limits = cfg.pressure.${name};
        in
        lib.optionals (limits != null) (
          flag "--pressure" "${signal.flag}=${toString limits.hold}:${toString limits.shed}"
        );
    in
    assert lib.assertMsg (away != null) "budgetArgs: ownerBudgets.away must be set";
    flag "--budget-cores-millicores" (away.cores * 1000)
    ++ flag "--budget-memory-mib" away.memoryMiB
    ++ optionalFlag "--budget-max-jobs" away.maxJobs
    ++ flag "--present-budget-cores-millicores" (present.cores * 1000)
    ++ flag "--present-budget-memory-mib" present.memoryMiB
    ++ optionalFlag "--present-budget-max-jobs" present.maxJobs
    ++ lib.concatLists (lib.mapAttrsToList pressureFlag pressureSignals);

  mkCtlScript =
    {
      pkgs,
      runtimeInputs ? [ ],
      pauseFileExpr,
      inhibitFile,
      gatePath,
      startIfStopped,
      showService,
    }:
    pkgs.writeShellApplication {
      name = "garimpo-worker-ctl";
      runtimeInputs = [ pkgs.coreutils ] ++ runtimeInputs;
      text = ''
        usage() {
          echo "usage: garimpo-worker-ctl [status|check|resume|pause [<number>s|m|h|d]]" >&2
          exit 2
        }

        pause_file=${pauseFileExpr}
        inhibit=${lib.escapeShellArg (if inhibitFile == null then "" else inhibitFile)}

        write_pause() {
          mkdir -p "$(dirname "$pause_file")"
          rm -f "$pause_file.new"
          (
            umask 022
            set -o noclobber
            printf '%s' "$1" > "$pause_file.new"
          )
          mv -fT "$pause_file.new" "$pause_file"
        }

        pause() {
          if [ "$#" -eq 0 ]; then
            write_pause ""
            echo "garimpo-worker paused until you run: garimpo-worker-ctl resume"
            return
          fi
          if [[ ! "$1" =~ ^([1-9][0-9]{0,5})([smhd])$ ]]; then
            usage
          fi
          local secs="''${BASH_REMATCH[1]}"
          case "''${BASH_REMATCH[2]}" in
            s) ;;
            m) secs=$((secs * 60)) ;;
            h) secs=$((secs * 3600)) ;;
            d) secs=$((secs * 86400)) ;;
          esac
          local until=$(($(date +%s) + secs))
          write_pause "$until"
          echo "garimpo-worker paused until $(date -d "@$until")"
        }

        show_pause() {
          if [ ! -e "$pause_file" ]; then
            echo "pause: none"
            return
          fi
          local until
          until="$(cat "$pause_file")"
          if [[ ! "$until" =~ ^[0-9]+$ ]]; then
            echo "pause: until resumed"
          elif [ "$until" -gt "$(date +%s)" ]; then
            echo "pause: until $(date -d "@$until")"
          else
            echo "pause: none"
          fi
        }

        command="''${1:-status}"
        if [ "$#" -gt 0 ]; then
          shift
        fi
        if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && [ "$command" != "pause" ]; }; then
          usage
        fi
        case "$command" in
          pause)
            pause "$@"
            ;;
          resume)
            rm -f "$pause_file"
            if [ -n "$inhibit" ]; then
              rm -f "$inhibit"
            fi
            ${startIfStopped}
            echo "garimpo-worker resumed"
            ;;
          check)
            ${
              if gatePath == null then
                ''echo "available"''
              else
                ''
                  if reason="$(${lib.escapeShellArg gatePath} 2>&1)"; then
                    echo "available"
                  elif [ -n "$reason" ]; then
                    echo "vetoed: $reason"
                    exit 1
                  else
                    echo "vetoed"
                    exit 1
                  fi
                ''
            }
            ;;
          status)
            ${showService}
            show_pause
            if [ -n "$inhibit" ] && [ -e "$inhibit" ]; then
              echo "inhibit: active ($inhibit)"
            else
              echo "inhibit: none"
            fi
            ;;
          *)
            usage
            ;;
        esac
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
      pauseFileExpr,
      extraWorkerArgs ? [ ],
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
      gc = cfg.nixGc;
      gateIntervalArg = lib.escapeShellArg (toString gate.intervalSeconds);
      gateHysteresisArg = lib.escapeShellArg (toString gate.hysteresisSeconds);
      gcTriggerEnabled = cfg.enableNix && gc.enable && gc.triggerDiskPercent != null;
      gcTriggerArg = lib.escapeShellArg (toString gc.triggerDiskPercent);
      gcTargetArg = lib.escapeShellArg (toString gc.targetDiskPercent);

      stateDirShellExpr =
        if stateDir ? literal then
          lib.escapeShellArg stateDir.literal
        else
          "\"$" + stateDir.shellVar + "\"";

      formatExport = envName: value: "export ${envName}=${lib.escapeShellArg value}";
      extraExportLines = lib.concatStringsSep "\n" (lib.mapAttrsToList formatExport extraExports);

      ownerActiveExecutable = resolveCustomGateExecutable cfg.ownerActiveCommand;
      workstationArgs =
        extraWorkerArgs
        ++ lib.optionals (ownerActiveExecutable != null) [
          "--owner-active-cmd"
          ownerActiveExecutable
        ]
        ++ lib.optionals (isBudgeted cfg) (budgetArgs cfg);

      tokenBlock =
        assert lib.assertMsg (
          cfg.tokenFile == null || isSecretPath cfg.tokenFile
        ) "mkLauncherScript: tokenFile must be null or a secret host path";
        if cfg.tokenFile == null then
          ""
        else if tokenMode == "systemd-credentials" then
          ''
            if [ -z "''${CREDENTIALS_DIRECTORY:-}" ] \
              || [ ! -f "$CREDENTIALS_DIRECTORY/token" ] \
              || [ ! -r "$CREDENTIALS_DIRECTORY/token" ] \
              || [ ! -s "$CREDENTIALS_DIRECTORY/token" ]; then
              echo "garimpo-worker: missing systemd token credential" >&2
              exit 1
            fi
            export GARIMPO_WORKER_TOKEN_FILE="$CREDENTIALS_DIRECTORY/token"
            args+=(--token-file "$CREDENTIALS_DIRECTORY/token")
          ''
        else if tokenMode == "direct-file" then
          ''
            token_file=${lib.escapeShellArg cfg.tokenFile}
            if [ ! -f "$token_file" ] || [ ! -r "$token_file" ] || [ ! -s "$token_file" ]; then
              echo "garimpo-worker: token file missing, empty, or unreadable: $token_file" >&2
              exit 1
            fi
            export GARIMPO_WORKER_TOKEN_FILE="$token_file"
            args+=(--token-file "$token_file")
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

        ${tokenBlock}

        args+=(--pause-file ${pauseFileExpr})
        ${lib.optionalString (cfg.cacheUrl != null) ''
          export GARIMPO_WORKER_CACHE_URL=${lib.escapeShellArg cfg.cacheUrl}
          args+=(--cache-url ${lib.escapeShellArg cfg.cacheUrl})
        ''}
        ${lib.optionalString (cfg.bindInterface != null) ''
          args+=(--bind-interface ${lib.escapeShellArg cfg.bindInterface})
        ''}
        ${lib.optionalString (cfg.bindAddress != null) ''
          args+=(--bind-address ${lib.escapeShellArg cfg.bindAddress})
        ''}
        ${lib.concatMapStringsSep "\n" (arg: "args+=(${lib.escapeShellArg arg})") workstationArgs}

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

        ${lib.optionalString gcTriggerEnabled ''
          args+=(
            --nix-gc-trigger-disk-percent ${gcTriggerArg}
          )
          ${lib.optionalString (gc.targetDiskPercent != null) ''
            args+=(
              --nix-gc-target-disk-percent ${gcTargetArg}
            )
          ''}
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
    isBudgeted
    mkCtlScript
    sharedOptions
    sharedPresetConfig
    cacheSettings
    nixGcSettings
    defaultLeaseDiskPercent
    sharedNixGcDefaults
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
