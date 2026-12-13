{ lib }:
let
  matches = pattern: value: builtins.isString value && builtins.match pattern value != null;

  isHttpUrl = matches "https?://[^[:space:]]+";

  isSafeIdentifier = matches "[A-Za-z0-9._-]+";

  isSafeLabel = matches "[A-Za-z0-9._:/=-]+";

  isAbsoluteHostPath = path: matches "[^[:space:]]+" path && lib.hasPrefix "/" path;

  isSecretPath = path: isAbsoluteHostPath path && !lib.hasPrefix builtins.storeDir path;

  isTimeOfDay = matches "([01][0-9]|2[0-3]):[0-5][0-9]";

  timeToMinutes =
    value:
    let
      parts = builtins.match "([0-9]{2}):([0-9]{2})" value;
      hours = lib.toIntBase10 (builtins.elemAt parts 0);
      minutes = lib.toIntBase10 (builtins.elemAt parts 1);
    in
    hours * 60 + minutes;

  isSystemdSize = matches "(0|[1-9][0-9]*[KMGTPE]?|infinity)";

  isCpuQuota = matches "[1-9][0-9]*%";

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
        type = lib.types.str;
        default = "";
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

  sharedAssertions = cfg: [
    {
      assertion = isHttpUrl cfg.serverUrl;
      message = ''
        services.garimpo-worker.serverUrl must be an http:// or https:// URL
        without whitespace.
      '';
    }
    {
      assertion = isSafeIdentifier cfg.name;
      message = ''
        services.garimpo-worker.name must be non-empty and match [A-Za-z0-9._-]+.
      '';
    }
    {
      assertion = lib.all isSafeLabel cfg.labels;
      message = ''
        services.garimpo-worker.labels entries must match [A-Za-z0-9._:/=-]+.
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
        services.garimpo-worker.attic.cache must match [A-Za-z0-9._-]+.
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
    isHttpUrl
    isSafeIdentifier
    isSafeLabel
    isAbsoluteHostPath
    isSecretPath
    isTimeOfDay
    timeToMinutes
    isSystemdSize
    isCpuQuota
    sharedOptions
    sharedAssertions
    ;
}
