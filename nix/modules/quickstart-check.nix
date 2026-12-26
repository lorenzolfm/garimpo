{
  self,
  pkgs,
  assertAllPassed,
  evalDarwin,
  evalNixos,
}:
let
  inherit (pkgs) lib;
  inherit (pkgs.stdenv.hostPlatform) system;

  guide = ../../docs/quickstart.md;
  text = builtins.readFile guide;

  after =
    marker: from:
    let
      parts = lib.splitString marker from;
    in
    assert lib.assertMsg (
      builtins.length parts == 2
    ) "docs/quickstart.md: expected ${builtins.toJSON marker} once";
    lib.last parts;

  file =
    title:
    let
      body = after " title=\"${title}\"\n" text;
    in
    lib.head (lib.splitString "\n```" body) + "\n";

  module = title: import (builtins.toFile (baseNameOf title) (file title));

  garimpo = {
    inherit (self) nixosModules;
    packages.${system} = { inherit (self.packages.${system}) garimpo web; };
  };

  alreadyImported = {
    nixosModules.garimpo-worker = { };
    darwinModules.garimpo-worker = { };
  };

  evaluated =
    eval: title:
    let
      passed = assertAllPassed title (eval (module title { garimpo = alreadyImported; }));
      inherit (passed) config;
    in
    assert config.services.garimpo-worker.enable;
    config.services.garimpo-worker.name;

  machineFlake = (import (builtins.toFile "machine-flake.nix" (file "flake.nix"))).outputs {
    nixpkgs.lib.nixosSystem = lib.id;
    inherit garimpo;
  };
  inherit (machineFlake.nixosConfigurations) garimpo-host;

  workerNames = [
    (evaluated evalDarwin "garimpo-worker-macos.nix")
    (evaluated evalNixos "garimpo-worker-workstation.nix")
    (evaluated evalNixos "garimpo-worker-deploy.nix")
  ];

  offlineFlake = pkgs.writeText "garimpo-quickstart-nixpkgs.nix" ''
    {
      outputs = _: {
        legacyPackages.${system}.runCommand =
          name: env: script:
          derivation (env // {
            inherit name;
            system = "${system}";
            builder = "/bin/sh";
            args = [ "-c" script ];
          });
      };
    }
  '';

  offlineNixpkgs = pkgs.runCommand "garimpo-quickstart-nixpkgs" { } ''
    install -D -m 644 ${offlineFlake} "$out/nixpkgs/flake.nix"
    tar --sort=name --mtime=@1 --owner=0 --group=0 -czf "$out/nixpkgs.tar.gz" -C "$out" nixpkgs
  '';

  demo = lib.mapAttrs (_: title: lib.replaceStrings [ "x86_64-linux" ] [ system ] (file title)) {
    "flake.nix" = "demo/flake.nix";
    "ci.toml" = "demo/ci.toml";
    "deploy-step.toml" = "demo/ci.toml, new step";
    "deploy.sh" = "demo/deploy.sh";
  };

  setup = lib.genAttrs [ "settings.env" "make-secrets.sh" "projects.toml" ] file // {
    "new-project.toml" = file "projects.toml, new entry";
    "no-login.env" = file "settings.env, new entries";
  };

  directory = name: files: pkgs.linkFarm name (lib.mapAttrs pkgs.writeText files);

  fakeGitHub = pkgs.writeShellApplication {
    name = "fake-github";
    runtimeInputs = [
      pkgs.gitMinimal
      pkgs.python3
    ];
    text = ''exec python3 ${../../scripts/fake-github.py} "$@"'';
  };

  offline = {
    virtualisation = {
      cores = 2;
      memorySize = 3072;
      diskSize = 8192;
      writableStore = true;
      additionalPaths = [ offlineNixpkgs ];
    };
    nix.settings = {
      experimental-features = [
        "nix-command"
        "flakes"
      ];
      substituters = lib.mkForce [ ];
      flake-registry = "";
    };
  };

  cloneFrom = host: {
    services.garimpo-worker = {
      nixGc.enable = false;
      extraArgs = [
        "--git-base-url"
        "http://${host}:9000"
      ];
    };
  };

  serverModule = {
    imports = [
      (module "garimpo-cache.nix")
      (module "garimpo-server.nix")
    ];
    services.postgresql.settings = {
      fsync = false;
      synchronous_commit = false;
      full_page_writes = false;
    };
    systemd.services.garimpo.environment.GITHUB_API_BASE_URL = "http://127.0.0.1:9000";
  };

  withWorker = [
    serverModule
    (module "garimpo-worker.nix")
    (cloneFrom "127.0.0.1")
  ];

  noLogin.systemd.services.garimpo-web.environment = import (
    builtins.toFile "no-login.nix" "{ ${file "garimpo-server.nix, new entry"} }"
  );

  server = {
    imports = [ offline ];
    networking.firewall.allowedTCPPorts = [
      9000
      50051
    ];
    environment.systemPackages = [
      fakeGitHub
      pkgs.gitMinimal
      pkgs.grpcurl
      pkgs.nix-eval-jobs
      pkgs.openssl
      self.packages.${system}.garimpo-worker
    ];
    systemd.services = {
      fake-github = {
        wantedBy = [ "multi-user.target" ];
        serviceConfig.ExecStart = "${lib.getExe fakeGitHub} serve";
      };
      tailnet = {
        wantedBy = [ "multi-user.target" ];
        after = [ "network-online.target" ];
        wants = [ "network-online.target" ];
        serviceConfig = {
          ExecStart = lib.concatStringsSep " " [
            (lib.getExe pkgs.socat)
            "TCP-LISTEN:50051,bind=192.168.1.2,fork,reuseaddr"
            "TCP:127.0.0.1:50051"
          ];
          Restart = "on-failure";
        };
      };
    };
    specialisation = {
      server.configuration = serverModule;
      worker.configuration.imports = withWorker;
      no-login.configuration.imports = withWorker ++ [ noLogin ];
    };
  };

  deployer =
    { nodes, ... }:
    {
      imports = [ offline ];
      networking.hosts.${nodes.server.networking.primaryIPAddress} = [
        "garimpo-host.your-tailnet.ts.net"
      ];
      specialisation.worker.configuration.imports = [
        (module "garimpo-worker-deploy.nix")
        (cloneFrom "garimpo-host.your-tailnet.ts.net")
      ];
    };
in
assert lib.assertMsg (
  map baseNameOf garimpo-host.modules == [
    "configuration.nix"
    "garimpo-cache.nix"
    "garimpo-server.nix"
  ]
  && garimpo-host.specialArgs == { inherit garimpo; }
) "docs/quickstart.md: flake.nix misses a module or doesn't pass garimpo to it";
assert
  workerNames == [
    "mac-1"
    "desktop-1"
    "deployer-1"
  ];
{
  quickstartFlags =
    pkgs.runCommand "garimpo-quickstart-flags" { nativeBuildInputs = [ pkgs.python3 ]; }
      ''
        python3 ${../../scripts/check-quickstart.py} ${guide} \
          --garimpo ${lib.getExe self.packages.${system}.garimpo} \
          --garimpo-worker ${lib.getExe self.packages.${system}.garimpo-worker} \
          --web ${self.packages.${system}.web}
        touch "$out"
      '';

  quickstart = pkgs.testers.runNixOSTest {
    name = "garimpo-quickstart";
    requiredFeatures.kvm = false;
    node.specialArgs = { inherit garimpo; };
    nodes = { inherit server deployer; };
    testScript = ''
      GUIDE = "${guide}"
      DEMO = "${directory "garimpo-quickstart-demo" demo}"
      SETUP = "${directory "garimpo-quickstart-setup" setup}"
      NIXPKGS = "${offlineNixpkgs}"
      PROTO = "${../../proto}"
    ''
    + builtins.readFile ../../scripts/test-quickstart.py;
  };
}
