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

  sharedOptions =
    {
      self,
      pkgs,
      defaultName,
    }:
    {
      enable = lib.mkEnableOption "garimpo-worker CI and fuzzing agent";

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
    sharedAssertions
    ;
}
