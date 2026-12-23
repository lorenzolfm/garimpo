{
  lib,
  pkgs,
  cfg,
}:
let
  inherit (cfg) batch;
  runtimeDir = "/run/garimpo-batch";
  socket = "${runtimeDir}/podman.sock";
  dataDir = "${batch.stateDir}/data";
  unitCgroup = "/garimpo.slice/garimpo-worker.slice/garimpo-batch.service";
  connectionGroup = "garimpo-batch";
  prepare = "garimpo-batch-prepare";

  toml = pkgs.formats.toml { };

  containersConf = toml.generate "garimpo-batch-containers.conf" {
    containers = {
      init_path = "${pkgs.catatonit}/bin/catatonit";
      log_driver = "k8s-file";
      netns = "none";
    };
    engine = {
      cgroup_manager = "cgroupfs";
      events_logger = "none";
      runtime = "crun";
      runtimes.crun = [ "${pkgs.crun}/bin/crun" ];
    };
  };

  storageConf = toml.generate "garimpo-batch-storage.conf" {
    storage = {
      driver = "overlay";
      graphroot = "${batch.stateDir}/storage";
      runroot = "${runtimeDir}/containers";
    };
  };

  clientConfig = "${batch.stateDir}/home/.config/containers";

  policy = pkgs.writeText "garimpo-batch-policy.json" (
    builtins.toJSON { default = [ { type = "insecureAcceptAnything"; } ]; }
  );

  environment = {
    CONTAINERS_CONF = "${containersConf}";
    CONTAINERS_STORAGE_CONF = "${storageConf}";
  };

  client = pkgs.writeShellApplication {
    name = "garimpo-batch-podman";
    text = ''
      connect=(${lib.getExe pkgs.podman} --remote --url "unix://${socket}")
      if [ "''${1-}" = run ]; then
        shift
        exec "''${connect[@]}" run --cgroup-parent=${unitCgroup}/jobs "$@"
      fi
      exec "''${connect[@]}" "$@"
    '';
  };

  loadImages = pkgs.writeShellApplication {
    name = "garimpo-batch-images";
    runtimeInputs = [
      client
      pkgs.coreutils
      pkgs.skopeo
    ];
    text = ''
      auth=()
      if [ -e "''${CREDENTIALS_DIRECTORY:-/nonexistent}/registry-auth" ]; then
        auth=(--authfile "$CREDENTIALS_DIRECTORY/registry-auth")
      fi
      map_to_job_user() {
        garimpo-batch-podman rm --force --ignore ${prepare} > /dev/null
        garimpo-batch-podman create --name ${prepare} --pull=never --network=none \
          --userns=keep-id:uid=65532,gid=65532 --user=65532:65532 "$1" true > /dev/null
        garimpo-batch-podman rm --force ${prepare} > /dev/null
      }
      work="$(mktemp --directory)"
      trap 'rm --recursive --force -- "$work"' EXIT
      status=0
      for image in "$@"; do
        known="$STATE_DIRECTORY/$(printf '%s' "$image" | sha256sum | cut --characters=1-64)"
        if ! digest="$(skopeo inspect "''${auth[@]}" --format '{{.Digest}}' "docker://$image")"
        then
          printf 'could not look up %s\n' "$image" >&2
          status=1
          continue
        fi
        if [ -f "$known" ] && [ "$(cat "$known")" = "$digest" ] \
          && garimpo-batch-podman image exists "$image"; then
          continue
        fi
        rm --force -- "$work/image.tar"
        if skopeo --policy ${policy} copy --quiet "''${auth[@]}" \
          "docker://''${image%:*}@$digest" "docker-archive:$work/image.tar:$image" \
          && garimpo-batch-podman load --quiet --input "$work/image.tar" \
          && map_to_job_user "$image"; then
          printf '%s' "$digest" > "$known"
        else
          printf 'could not load %s\n' "$image" >&2
          status=1
        fi
      done
      garimpo-batch-podman image prune --force > /dev/null || status=1
      exit "$status"
    '';
  };

  priority = {
    Slice = "garimpo-worker.slice";
    Nice = cfg.resources.nice;
    CPUSchedulingPolicy = cfg.resources.cpuSchedulingPolicy;
    IOSchedulingClass = cfg.resources.ioSchedulingClass;
    OOMScoreAdjust = cfg.resources.oomScoreAdjust;
  };

  hiddenFromJobs = [
    "-${cfg.stateDir}"
    "-/run/credentials"
    "-/run/secrets"
    "-/run/secrets.d"
    "-/run/garimpo-nix-daemon"
    "-/run/docker.sock"
    "-/nix/var/nix/daemon-socket"
    "-/var/lib/sops-nix"
  ]
  ++ lib.optional (cfg.tokenFile != null) "-${cfg.tokenFile}"
  ++ lib.optional (batch.registryAuthFile != null) "-${batch.registryAuthFile}";
in
{
  inherit dataDir;

  workerArgs = [
    "--batch-backend"
    "podman"
    "--podman-bin"
    (lib.getExe client)
    "--batch-data-dir"
    dataDir
    "--batch-max-cpu-millicores"
    (toString batch.maxCpuMillicores)
    "--batch-max-memory-mib"
    (toString batch.maxMemoryMiB)
  ];

  groups.${connectionGroup} = { };

  tmpfilesRules = [
    "d ${batch.stateDir} 0700 ${cfg.user} ${cfg.group} -"
    "d ${dataDir} 0700 ${cfg.user} ${cfg.group} -"
    "e ${dataDir}/projects/*/reports - - - 14d"
  ];

  sockets.garimpo-batch = {
    description = "Socket of the Podman that runs garimpo's batch jobs";
    wantedBy = [ "sockets.target" ];
    listenStreams = [ socket ];
    socketConfig = {
      SocketUser = cfg.user;
      SocketGroup = connectionGroup;
      SocketMode = "0660";
      DirectoryMode = "0755";
    };
  };

  services = {
    garimpo-batch = {
      description = "Rootless Podman that runs garimpo's batch jobs";
      requires = [ "garimpo-batch.socket" ];
      after = [ "garimpo-batch.socket" ];
      before = [ "garimpo-worker.service" ];
      bindsTo = [ "garimpo-worker.service" ];
      path = [ "/run/wrappers" ];
      environment = environment // {
        HOME = "${batch.stateDir}/home";
        XDG_RUNTIME_DIR = "${runtimeDir}/user";
      };
      serviceConfig = priority // {
        Type = "exec";
        User = cfg.user;
        Group = cfg.group;
        ExecStartPre = [
          "${pkgs.coreutils}/bin/mkdir --parents ${clientConfig}"
          "${pkgs.coreutils}/bin/ln --symbolic --force ${policy} ${clientConfig}/policy.json"
        ];
        ExecStart = "${lib.getExe pkgs.podman} system service --time=0";
        RuntimeDirectory = "garimpo-batch/user garimpo-batch/containers";
        RuntimeDirectoryMode = "0700";
        WorkingDirectory = batch.stateDir;
        UMask = "0077";
        Delegate = true;
        DelegateSubgroup = "podman";
        KillMode = "control-group";
        TimeoutStopSec = "30s";
        OOMPolicy = "continue";
        LimitNOFILE = 1048576;
        TasksMax = "infinity";

        PrivateNetwork = true;
        PrivateTmp = true;
        PrivateDevices = true;
        PrivateIPC = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        ReadWritePaths = [ batch.stateDir ];
        InaccessiblePaths = hiddenFromJobs;
        RestrictRealtime = true;
        LockPersonality = true;
        SystemCallArchitectures = "native";
      };
    };

    garimpo-batch-images = lib.mkIf (batch.images != [ ]) {
      description = "Fetch the images of garimpo's batch jobs";
      requires = [ "garimpo-batch.socket" ];
      wants = [ "network-online.target" ];
      after = [
        "garimpo-batch.socket"
        "garimpo-worker.service"
        "network-online.target"
      ];
      inherit environment;
      serviceConfig =
        priority
        // {
          Type = "oneshot";
          ExecCondition = "${pkgs.systemd}/bin/systemctl is-active --quiet garimpo-worker.service";
          ExecStart = lib.escapeShellArgs ([ (lib.getExe loadImages) ] ++ batch.images);
          DynamicUser = true;
          SupplementaryGroups = [ connectionGroup ];
          StateDirectory = "garimpo-batch-images";
          CacheDirectory = "garimpo-batch-images";
          Environment = [
            "HOME=%C/garimpo-batch-images"
            "TMPDIR=%C/garimpo-batch-images"
          ];
          UMask = "0077";
          TimeoutStartSec = "1h";
          PrivateDevices = true;
          ProtectHome = true;
          ProtectKernelTunables = true;
          ProtectKernelModules = true;
          ProtectControlGroups = true;
          NoNewPrivileges = true;
          CapabilityBoundingSet = "";
          InaccessiblePaths = [
            "-${cfg.stateDir}"
            "-/var/lib/sops-nix"
            "-/run/docker.sock"
          ];
        }
        // lib.optionalAttrs (batch.registryAuthFile != null) {
          LoadCredential = [ "registry-auth:${batch.registryAuthFile}" ];
        };
    };
  };

  timers.garimpo-batch-images = lib.mkIf (batch.images != [ ]) {
    description = "Look for new images of garimpo's batch jobs";
    wantedBy = [ "timers.target" ];
    timerConfig = {
      OnCalendar = batch.imagesCalendar;
      RandomizedDelaySec = "10min";
    };
  };
}
