{
  self,
  nixpkgs,
  pkgs,
  runnerEntrypoint,
}:
let
  inherit (pkgs) lib;

  fakeWorker = pkgs.writeShellApplication {
    name = "garimpo-worker";
    runtimeInputs = [ pkgs.coreutils ];
    text = ''
      printf 'ARGV:'
      for arg in "$@"; do
        printf ' [%s]' "$arg"
      done
      printf '\n'
      env | LC_ALL=C sort | grep '^GARIMPO_WORKER_' || true
    '';
  };

  failedAssertions =
    eval: map (item: item.message) (builtins.filter (item: !item.assertion) eval.config.assertions);

  assertAllPassed =
    label: eval:
    let
      failures = failedAssertions eval;
    in
    assert lib.assertMsg (
      failures == [ ]
    ) "${label}: unexpected assertion failures: ${lib.concatStringsSep "; " failures}";
    eval;

  assertSomeFailed =
    label: eval:
    let
      failures = failedAssertions eval;
    in
    assert lib.assertMsg (failures != [ ]) "${label}: expected an assertion failure, got none";
    true;

  smallAway = {
    cores = 4;
    memoryMiB = 8192;
  };

  badBudgets = [
    {
      ownerBudgets.present = {
        cores = 1;
        memoryMiB = 1024;
      };
    }
    {
      ownerBudgets = {
        away = smallAway;
        present.cores = 1;
      };
    }
    {
      ownerBudgets = {
        away = smallAway;
        present = {
          cores = 8;
          memoryMiB = 1024;
        };
      };
    }
    {
      pressure.diskUsedPercent = {
        hold = 70;
        shed = 80;
      };
    }
    {
      ownerBudgets.away = smallAway;
      pressure.memoryAvailableMiB = {
        hold = 1024;
        shed = 2048;
      };
    }
    {
      ownerBudgets.away = smallAway;
      environment.NIX_REMOTE = "daemon";
    }
    {
      nixDaemon.enable = true;
      enableNix = false;
    }
  ];

  testCache = {
    url = "https://garimpo.test/cache/main";
    publicKey = "main:jsYxrjpZdCmsfLFTrbKjrm/CBUDPqjn007YXpaRKRhg=";
  };

  hasCache =
    config:
    builtins.elem testCache.url config.nix.settings.extra-substituters
    && builtins.elem testCache.publicKey config.nix.settings.extra-trusted-public-keys;

  darwinStubModule =
    { lib, ... }:
    {
      options = {
        assertions = lib.mkOption {
          type = lib.types.listOf lib.types.unspecified;
          default = [ ];
        };
        networking.hostName = lib.mkOption {
          type = lib.types.str;
          default = "macbook-test";
        };
        nix.settings = lib.mkOption {
          type = lib.types.attrsOf lib.types.anything;
          default = { };
        };
        nix.package = lib.mkOption {
          type = lib.types.package;
          default = pkgs.nix;
        };
        environment.systemPackages = lib.mkOption {
          type = lib.types.listOf lib.types.package;
          default = [ ];
        };
        system.activationScripts.postActivation.text = lib.mkOption {
          type = lib.types.lines;
          default = "";
        };
        launchd.user.agents = lib.mkOption {
          type = lib.types.attrsOf (
            lib.types.submodule {
              options.serviceConfig = lib.mkOption {
                type = lib.types.attrsOf lib.types.anything;
                default = { };
              };
            }
          );
          default = { };
        };
        launchd.daemons = lib.mkOption {
          type = lib.types.attrsOf (
            lib.types.submodule {
              options.serviceConfig = lib.mkOption {
                type = lib.types.attrsOf lib.types.anything;
                default = { };
              };
            }
          );
          default = { };
        };
      };
    };

  evalDarwin =
    module:
    lib.evalModules {
      specialArgs = { inherit pkgs; };
      modules = [
        darwinStubModule
        self.darwinModules.garimpo-worker
        module
      ];
    };

  darwinDefaultPkgEval = assertAllPassed "darwin-default-pkg" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      serverUrl = "https://garimpo.tail174781.ts.net";
    };
  });

  darwinAgentEval = assertAllPassed "darwin-agent" (evalDarwin {
    services.garimpo-worker = {
      caches = [ testCache ];
      enable = true;
      package = fakeWorker;
      serverUrl = "https://garimpo.tail174781.ts.net";
      labels = [
        "nix"
        "aarch64-darwin"
      ];
      tokenFile = "/etc/garimpo-worker/token";
      availabilityGate.enable = true;
    };
  });

  darwinCacheOverrideEval = assertAllPassed "darwin-cache-override" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      serverUrl = "https://garimpo.tail174781.ts.net";
      caches = [ testCache ];
    };
    nix.settings = {
      narinfo-cache-negative-ttl = 60;
      fallback = false;
    };
  });

  darwinDisabledWithCachesEval = assertAllPassed "darwin-disabled-with-caches" (evalDarwin {
    services.garimpo-worker = {
      enable = false;
      package = fakeWorker;
      serverUrl = "https://garimpo.tail174781.ts.net";
      caches = [ testCache ];
    };
  });

  darwinDaemonEval = assertAllPassed "darwin-daemon" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      mode = "daemon";
      user = "_garimpo-worker";
      group = "_garimpo-worker";
      serverUrl = "https://garimpo.tail174781.ts.net";
      name = "mac-mini-1";
      stateDir = "/var/lib/garimpo-worker";
      logFile = "/var/log/garimpo-worker.out.log";
      errorLogFile = "/var/log/garimpo-worker.err.log";
      tokenFile = "/etc/garimpo-worker/token";
      extraPackages = [ pkgs.jq ];
    };
  });

  darwinNegativeChecks = [
    (assertSomeFailed "darwin-deploy-with-cache" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.test";
        caches = [ testCache ];
        labels = [ "deploy" ];
      };
    }))
    (assertSomeFailed "darwin-mismatched-cache" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.test";
        caches = [ (testCache // { url = "https://garimpo.test/cache/other"; }) ];
      };
    }))
    (assertSomeFailed "darwin-bad-cache-url" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "http://garimpo.test:50051";
        cacheUrl = "https://cache.test/cache/main";
      };
    }))
    (assertSomeFailed "darwin-bad-bind-interface" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "http://garimpo.test:50051";
        bindInterface = "too-long-interface-name";
      };
    }))
    (assertSomeFailed "darwin-bad-bind-address" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "http://garimpo.test:50051";
        bindAddress = "0.0.0.0";
      };
    }))
    (assertSomeFailed "darwin-bad-caffeinate-per-job-path" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "http://garimpo.test:50051";
        caffeinatePerJob = true;
        caffeinatePath = "caffeinate";
      };
    }))
    (assertSomeFailed "darwin-missing-server-url" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
      };
    }))
    (assertSomeFailed "darwin-daemon-no-user" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        mode = "daemon";
        serverUrl = "https://garimpo.tail174781.ts.net";
      };
    }))
    (assertSomeFailed "darwin-daemon-root-user" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        mode = "daemon";
        user = "root";
        serverUrl = "https://garimpo.tail174781.ts.net";
      };
    }))
    (assertSomeFailed "darwin-daemon-uid-zero-user" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        mode = "daemon";
        user = "0";
        serverUrl = "https://garimpo.tail174781.ts.net";
      };
    }))
    (assertSomeFailed "darwin-daemon-wheel-group" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        mode = "daemon";
        user = "_garimpo-worker";
        group = "wheel";
        serverUrl = "https://garimpo.tail174781.ts.net";
      };
    }))
    (assertSomeFailed "darwin-agent-with-user" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        mode = "agent";
        user = "lorenzo";
        serverUrl = "https://garimpo.tail174781.ts.net";
      };
    }))
    (assertSomeFailed "darwin-store-token" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        tokenFile = "${builtins.storeDir}/secret";
      };
    }))
    (assertSomeFailed "darwin-double-slash-store-token" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        tokenFile = "/${builtins.storeDir}/secret";
      };
    }))
    (assertSomeFailed "darwin-traversal-store-token" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        tokenFile = "/etc/..${builtins.storeDir}/secret";
      };
    }))
    (assertSomeFailed "darwin-tilde-statedir" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        stateDir = "~/garimpo-worker";
      };
    }))
    (assertSomeFailed "darwin-root-statedir" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        stateDir = "/";
      };
    }))
    (assertSomeFailed "darwin-clobber-path" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        environment.PATH = "/custom/bin";
      };
    }))
    (assertSomeFailed "darwin-clobber-nix-config" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        environment.NIX_CONFIG = "cores = 16";
      };
    }))
    (assertSomeFailed "darwin-empty-gate" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        availabilityGate = {
          enable = true;
          inhibitFile = null;
          requireAcPower = false;
          minIdleSeconds = null;
          maxRootDiskPercent = null;
        };
      };
    }))
    (assertSomeFailed "darwin-relative-gate-command" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        availabilityGate = {
          enable = true;
          command = "relative/gate.sh";
        };
      };
    }))
    (assertSomeFailed "darwin-relative-caffeinate-path" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        alwaysOn = true;
        caffeinatePath = "caffeinate";
      };
    }))
    (assertSomeFailed "darwin-root-caffeinate-path" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        alwaysOn = true;
        caffeinatePath = "/";
      };
    }))
    (assertSomeFailed "darwin-traversal-caffeinate-path" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        alwaysOn = true;
        caffeinatePath = "/usr/bin/../bin/caffeinate";
      };
    }))
    (assertSomeFailed "darwin-dedicated-missing-user" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        preset = "dedicated";
        serverUrl = "https://garimpo.tail174781.ts.net";
      };
    }))
    (assertSomeFailed "darwin-lease-disk-above-stop" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        availabilityGate = {
          enable = true;
          maxRootDiskPercent = 85;
          leaseMaxRootDiskPercent = 85;
        };
      };
    }))
    (assertSomeFailed "darwin-nix-gc-min-above-max" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        nixGc = {
          minFreeGiB = 48;
          maxFreeGiB = 48;
        };
      };
    }))
    (assertSomeFailed "darwin-nix-gc-target-above-trigger" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        nixGc = {
          triggerDiskPercent = 75;
          targetDiskPercent = 75;
        };
      };
    }))
  ];

  darwinDedicatedPresetEval = assertAllPassed "darwin-preset-dedicated" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      preset = "dedicated";
      user = "_garimpo-worker";
      serverUrl = "https://garimpo.tail174781.ts.net";
      tokenFile = "/etc/garimpo-worker/token";
    };
  });

  darwinDedicatedOverrideEval = assertAllPassed "darwin-preset-dedicated-override" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      preset = "dedicated";
      mode = "agent";
      alwaysOn = false;
      maxConcurrency = 4;
      resources.nice = 5;
      availabilityGate.enable = true;
      serverUrl = "https://garimpo.tail174781.ts.net";
    };
  });

  darwinWorkstationPresetEval = assertAllPassed "darwin-preset-workstation" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      preset = "workstation";
      serverUrl = "https://garimpo.tail174781.ts.net";
      tokenFile = "/etc/garimpo-worker/token";
    };
  });

  darwinWorkstationOverrideEval = assertAllPassed "darwin-preset-workstation-override" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      preset = "workstation";
      alwaysOn = true;
      resources.nice = 10;
      availabilityGate = {
        minIdleSeconds = null;
        maxRootDiskPercent = 75;
      };
      serverUrl = "https://garimpo.tail174781.ts.net";
    };
  });

  darwinBudgetedModule = mode: {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      preset = "workstation";
      serverUrl = "http://garimpo.test:50051";
      ownerBudgets.away = smallAway;
    }
    // mode;
  };

  darwinBudgetedEval = assertAllPassed "darwin-budgeted" (evalDarwin (darwinBudgetedModule { }));

  darwinBudgetedDaemonEval = assertAllPassed "darwin-budgeted-daemon" (
    evalDarwin (darwinBudgetedModule {
      mode = "daemon";
      user = "_garimpo-worker";
      owner = "alice";
    })
  );

  darwinBudgetFailures = map (
    settings:
    assertSomeFailed "darwin-bad-budget" (evalDarwin {
      services.garimpo-worker = lib.recursiveUpdate {
        enable = true;
        package = fakeWorker;
        serverUrl = "http://garimpo.test:50051";
      } settings;
    })
  ) badBudgets;

  darwinLauncher =
    service:
    let
      args = service.ProgramArguments;
      prefix = "/bin/wait4path /nix/store && exec ";
      launcher = lib.removePrefix prefix (lib.last args);
    in
    assert lib.assertMsg (
      args == [
        "/bin/sh"
        "-c"
        "${prefix}${launcher}"
      ]
      && lib.hasPrefix "/nix/store/" launcher
      && lib.hasSuffix "/bin/garimpo-worker-darwin-launch" launcher
    ) "launchd must wait for /nix/store and exec the worker launcher";
    launcher;

  darwinBudgetedCfg = darwinBudgetedEval.config;
  darwinBudgetedSvc = darwinBudgetedCfg.launchd.user.agents.garimpo-worker.serviceConfig;
  darwinBudgetedNix = darwinBudgetedCfg.launchd.daemons.garimpo-nix-daemon.serviceConfig;
  darwinBudgetedGate = darwinBudgetedCfg.services.garimpo-worker.availabilityGate;
  darwinBudgetedLaunch = darwinLauncher darwinBudgetedSvc;
  darwinActivation = darwinBudgetedDaemonEval.config.system.activationScripts.postActivation.text;
  darwinNixRemote = "unix:///var/run/garimpo-nix-daemon/socket";
  darwinBudgetedCtl = lib.getExe (builtins.head darwinBudgetedCfg.environment.systemPackages);

  darwinCustomAppGate = pkgs.writeShellApplication {
    name = "custom-darwin-gate-app";
    text = "exit 0";
  };

  darwinCustomOnlyGateEval = assertAllPassed "darwin-custom-only-gate" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      serverUrl = "https://garimpo.tail174781.ts.net";
      nixGc.triggerDiskPercent = null;
      availabilityGate = {
        enable = true;
        inhibitFile = null;
        requireAcPower = false;
        minIdleSeconds = null;
        maxRootDiskPercent = null;
        command = darwinCustomAppGate;
      };
    };
  });

  darwinAgentCfg = darwinAgentEval.config;
  darwinAgentSvc = darwinAgentCfg.launchd.user.agents.garimpo-worker.serviceConfig;
  darwinCacheOverrideCfg = darwinCacheOverrideEval.config;
  darwinDisabledWithCachesCfg = darwinDisabledWithCachesEval.config;
  darwinDaemonCfg = darwinDaemonEval.config;
  darwinDaemonSvc = darwinDaemonCfg.launchd.daemons.garimpo-worker.serviceConfig;
  darwinDedicatedCfg = darwinDedicatedPresetEval.config;
  darwinDedicatedSvc = darwinDedicatedCfg.launchd.daemons.garimpo-worker.serviceConfig;
  darwinDedicatedOverrideCfg = darwinDedicatedOverrideEval.config;
  darwinDedicatedOverrideSvc =
    darwinDedicatedOverrideCfg.launchd.user.agents.garimpo-worker.serviceConfig;
  darwinWorkstationCfg = darwinWorkstationPresetEval.config;
  darwinWorkstationSvc = darwinWorkstationCfg.launchd.user.agents.garimpo-worker.serviceConfig;
  darwinWorkstationOverrideCfg = darwinWorkstationOverrideEval.config;
  darwinWorkstationOverrideSvc =
    darwinWorkstationOverrideCfg.launchd.user.agents.garimpo-worker.serviceConfig;

  darwinDefaultPkgName = darwinDefaultPkgEval.config.services.garimpo-worker.package.pname;

  darwinStaticAssertions =
    assert hasCache darwinAgentCfg;
    assert lib.assertMsg (
      darwinAgentCfg.nix.settings.narinfo-cache-negative-ttl == 0
    ) "darwin non-empty caches must default narinfo-cache-negative-ttl to 0";
    assert lib.assertMsg (
      darwinAgentCfg.nix.settings.fallback == true
    ) "darwin non-empty caches must default fallback to true";
    assert lib.assertMsg (
      !(darwinDaemonCfg.nix.settings ? narinfo-cache-negative-ttl)
    ) "darwin empty caches must omit narinfo-cache-negative-ttl";
    assert lib.assertMsg (
      !(darwinDaemonCfg.nix.settings ? fallback)
    ) "darwin empty caches must omit fallback";
    assert hasCache darwinCacheOverrideCfg;
    assert lib.assertMsg (
      darwinCacheOverrideCfg.nix.settings.narinfo-cache-negative-ttl == 60
    ) "darwin explicit host narinfo-cache-negative-ttl must override lib.mkDefault";
    assert lib.assertMsg (
      darwinCacheOverrideCfg.nix.settings.fallback == false
    ) "darwin explicit host fallback must override lib.mkDefault";
    assert lib.assertMsg (
      !(darwinDisabledWithCachesCfg.nix.settings ? extra-substituters)
    ) "disabled darwin worker must not set extra-substituters";
    assert lib.assertMsg (
      !(darwinDisabledWithCachesCfg.nix.settings ? narinfo-cache-negative-ttl)
    ) "disabled darwin worker must not set narinfo-cache-negative-ttl";
    assert lib.assertMsg (
      !(darwinDisabledWithCachesCfg.nix.settings ? fallback)
    ) "disabled darwin worker must not set fallback";
    assert lib.all lib.id darwinBudgetFailures;
    assert lib.assertMsg (
      darwinBudgetedNix.Nice == 19
      && darwinBudgetedNix.ProcessType == "Background"
      && darwinBudgetedNix.LowPriorityIO
      && darwinBudgetedNix.LowPriorityBackgroundIO
      && darwinBudgetedSvc.EnvironmentVariables.NIX_REMOTE == darwinNixRemote
    ) "a budgeted Mac must build through its own low-priority Nix daemon";
    assert lib.assertMsg (
      darwinBudgetedGate.minIdleSeconds == null
      && darwinBudgetedGate.maxRootDiskPercent == null
      && darwinBudgetedGate.requireAcPower
    ) "with budgets, a Mac's gate must keep only the hard vetoes";
    assert lib.assertMsg (lib.hasInfix "chown alice /var/db/garimpo-worker" darwinActivation)
      "the owner must own the pause directory in daemon mode";
    assert lib.assertMsg (
      !(darwinAgentCfg.nix.settings ? use-cgroups)
    ) "darwin module must not set use-cgroups";
    assert lib.assertMsg (
      darwinDefaultPkgName == "garimpo-worker"
    ) "darwin default package must be garimpo-worker";
    assert lib.assertMsg (
      darwinAgentCfg.launchd.daemons == { }
    ) "agent mode must not define launchd.daemons";
    assert lib.assertMsg (
      darwinAgentSvc.Label == "org.garimpo.worker"
    ) "launchd Label must be org.garimpo.worker";
    assert lib.assertMsg (
      darwinAgentSvc.ProcessType == "Background"
    ) "launchd ProcessType must default to Background";
    assert lib.assertMsg (darwinAgentSvc.Nice == 19) "launchd Nice must default to 19";
    assert lib.assertMsg (darwinAgentSvc.LowPriorityIO == true) "LowPriorityIO must be true";
    assert lib.assertMsg (
      darwinAgentSvc.LowPriorityBackgroundIO == true
    ) "LowPriorityBackgroundIO must be true";
    assert lib.assertMsg (
      darwinAgentSvc.KeepAlive == { SuccessfulExit = false; }
    ) "gated agent KeepAlive must only restart on non-zero exit";
    assert lib.assertMsg (
      darwinAgentSvc.StartInterval == 300
    ) "gated agent StartInterval must default to 300";
    assert lib.assertMsg (
      darwinAgentSvc.SoftResourceLimits.NumberOfFiles == 65536
    ) "NumberOfFiles must be raised to 65536";
    assert lib.assertMsg (
      lib.hasInfix "cores = 4" darwinAgentSvc.EnvironmentVariables.NIX_CONFIG
      && lib.hasInfix "max-jobs = 1" darwinAgentSvc.EnvironmentVariables.NIX_CONFIG
    ) "NIX_CONFIG must bound nix-daemon cores and max-jobs";
    assert lib.assertMsg (
      darwinDaemonCfg.launchd.user.agents == { }
    ) "daemon mode must not define launchd.user.agents";
    assert lib.assertMsg (
      darwinDaemonSvc.UserName == "_garimpo-worker"
    ) "daemon UserName must match configured user";
    assert lib.assertMsg (
      !(darwinDaemonSvc ? WorkingDirectory)
    ) "launchd plist must not set WorkingDirectory before stateDir creation";
    assert lib.assertMsg
      (lib.hasInfix (builtins.unsafeDiscardStringContext "${lib.getBin pkgs.jq}/bin") (
        builtins.unsafeDiscardStringContext darwinDaemonSvc.EnvironmentVariables.PATH
      ))
      "darwin service PATH must resolve multi-output package bin outputs";
    assert lib.assertMsg (
      let
        act = darwinDaemonCfg.system.activationScripts.postActivation.text;
        hasDir = lib.hasInfix "/var/lib/garimpo-worker" act;
        hasOwner = lib.hasInfix "_garimpo-worker:_garimpo-worker" act;
      in
      hasDir && hasOwner
    ) "daemon mode must provision and chown stateDir during postActivation";
    assert lib.assertMsg (
      darwinDaemonCfg.services.garimpo-worker.availabilityGate.inhibitFile
      == "/var/run/garimpo-worker/inhibit"
    ) "daemon mode inhibitFile must default outside world-writable /tmp";
    assert lib.assertMsg (darwinDaemonSvc.KeepAlive == true) "daemon must set KeepAlive = true";
    assert lib.assertMsg (
      darwinDaemonSvc.ProcessType == "Standard"
    ) "dedicated daemon ProcessType must default to Standard";
    assert lib.assertMsg (darwinDaemonSvc.Nice == 0) "dedicated daemon Nice must default to 0";
    assert lib.assertMsg (
      darwinDaemonSvc.LowPriorityIO == false
    ) "dedicated daemon LowPriorityIO must default to false";
    assert lib.assertMsg (
      darwinDaemonSvc.LowPriorityBackgroundIO == false
    ) "dedicated daemon LowPriorityBackgroundIO must default to false";
    assert lib.assertMsg (
      !(darwinDaemonSvc.EnvironmentVariables ? NIX_CONFIG)
    ) "dedicated daemon must not cap nix-daemon cores/max-jobs by default";
    assert lib.assertMsg (
      !(darwinDaemonSvc ? StartInterval)
    ) "ungated daemon must not set StartInterval";
    assert lib.assertMsg (
      let
        common = import ./common.nix { inherit lib; };
        resolvedPath = common.resolveCustomGateExecutable ./common.nix;
        resolvedApp = common.resolveCustomGateExecutable darwinCustomAppGate;
      in
      common.isUnderDir builtins.storeDir resolvedPath
      && builtins.getContext resolvedPath != { }
      && resolvedApp == lib.getExe darwinCustomAppGate
      && builtins.getContext resolvedApp != { }
    ) "resolveCustomGateExecutable must copy paths with store context and resolve mainProgram";
    assert lib.all (service: builtins.hasContext (darwinLauncher service)) [
      darwinAgentSvc
      darwinDaemonSvc
      darwinCustomOnlyGateEval.config.launchd.user.agents.garimpo-worker.serviceConfig
    ];
    assert lib.assertMsg (
      darwinDedicatedCfg.services.garimpo-worker.mode == "daemon"
      && darwinDedicatedCfg.services.garimpo-worker.alwaysOn == true
      && darwinDedicatedCfg.services.garimpo-worker.caffeinatePath == "/usr/bin/caffeinate"
      && darwinDedicatedCfg.services.garimpo-worker.maxConcurrency == 2
      && darwinDedicatedCfg.services.garimpo-worker.availabilityGate.enable == false
    ) "darwin dedicated preset must default to daemon, alwaysOn, concurrency 2, and no gate";
    assert lib.assertMsg (
      darwinDedicatedCfg.launchd.user.agents == { }
      && darwinDedicatedSvc.UserName == "_garimpo-worker"
      && darwinDedicatedSvc.ProcessType == "Standard"
      && darwinDedicatedSvc.Nice == 0
      && darwinDedicatedSvc.LowPriorityIO == false
      && darwinDedicatedSvc.LowPriorityBackgroundIO == false
      && darwinDedicatedSvc.KeepAlive == true
      && !(darwinDedicatedSvc.EnvironmentVariables ? NIX_CONFIG)
      && !(darwinDedicatedSvc ? StartInterval)
    ) "darwin dedicated preset must configure an uncapped Standard launchd daemon";
    assert lib.assertMsg (
      darwinDedicatedOverrideCfg.services.garimpo-worker.mode == "agent"
      && darwinDedicatedOverrideCfg.services.garimpo-worker.alwaysOn == false
      && darwinDedicatedOverrideCfg.services.garimpo-worker.maxConcurrency == 4
      && darwinDedicatedOverrideCfg.services.garimpo-worker.availabilityGate.enable == true
      && darwinDedicatedOverrideCfg.launchd.daemons == { }
      && darwinDedicatedOverrideSvc.ProcessType == "Standard"
      && darwinDedicatedOverrideSvc.Nice == 5
      && darwinDedicatedOverrideSvc.KeepAlive == { SuccessfulExit = false; }
    ) "darwin dedicated preset values must remain overridable";
    assert lib.assertMsg (
      darwinWorkstationCfg.services.garimpo-worker.mode == "agent"
      && darwinWorkstationCfg.services.garimpo-worker.alwaysOn == false
      && darwinWorkstationCfg.services.garimpo-worker.caffeinatePerJob == true
      && darwinWorkstationCfg.services.garimpo-worker.maxConcurrency == 1
      && darwinWorkstationCfg.services.garimpo-worker.availabilityGate.enable == true
      && darwinWorkstationCfg.services.garimpo-worker.availabilityGate.requireAcPower == true
      && darwinWorkstationCfg.services.garimpo-worker.availabilityGate.requireFullWake == true
      && darwinWorkstationCfg.services.garimpo-worker.availabilityGate.minIdleSeconds == 600
      && darwinWorkstationCfg.services.garimpo-worker.availabilityGate.maxRootDiskPercent == 85
      && darwinWorkstationCfg.services.garimpo-worker.availabilityGate.leaseMaxRootDiskPercent == 80
      && darwinWorkstationCfg.services.garimpo-worker.nixGc.triggerDiskPercent == 75
      && darwinWorkstationCfg.services.garimpo-worker.nixGc.targetDiskPercent == 70
      && darwinWorkstationCfg.nix.settings.min-free == 16 * 1024 * 1024 * 1024
      && darwinWorkstationCfg.nix.settings.max-free == 48 * 1024 * 1024 * 1024
    ) "darwin workstation preset must default to agent mode with AC, idle, disk, and GC gates";
    assert lib.assertMsg (
      darwinWorkstationCfg.launchd.daemons == { }
      && darwinWorkstationSvc.ProcessType == "Background"
      && darwinWorkstationSvc.Nice == 19
      && darwinWorkstationSvc.LowPriorityIO == true
      && darwinWorkstationSvc.LowPriorityBackgroundIO == true
      && darwinWorkstationSvc.KeepAlive == { SuccessfulExit = false; }
      && darwinWorkstationSvc.StartInterval == 300
      && lib.hasInfix "cores = 4" darwinWorkstationSvc.EnvironmentVariables.NIX_CONFIG
      && lib.hasInfix "max-jobs = 1" darwinWorkstationSvc.EnvironmentVariables.NIX_CONFIG
    ) "darwin workstation preset must configure low-priority Background QoS and Nix caps";
    assert lib.assertMsg (
      let
        worker = darwinWorkstationOverrideCfg.services.garimpo-worker;
        gate = worker.availabilityGate;
      in
      worker.alwaysOn == true
      && gate.minIdleSeconds == null
      && gate.maxRootDiskPercent == 75
      && gate.leaseMaxRootDiskPercent == 70
      && darwinWorkstationOverrideSvc.ProcessType == "Background"
      && darwinWorkstationOverrideSvc.Nice == 10
    ) "darwin workstation preset values must remain overridable";
    assert lib.assertMsg (
      let
        common = import ./common.nix { inherit lib; };
        badBranch = builtins.head (common.sharedPresetConfig { preset = "unknown"; }).contents;
        badPreset = builtins.tryEval badBranch.condition;
        badMode = builtins.tryEval (common.resolveWorkstationMode "unknown" false);
      in
      !badPreset.success && !badMode.success
    ) "preset helpers must reject unrecognized preset values";
    assert lib.assertMsg (
      darwinCustomOnlyGateEval.config.services.garimpo-worker.nixGc.triggerDiskPercent == null
      && darwinCustomOnlyGateEval.config.services.garimpo-worker.nixGc.targetDiskPercent == null
    ) "explicitly null nixGc.triggerDiskPercent must also clear targetDiskPercent";
    assert lib.assertMsg (lib.all lib.id darwinNegativeChecks) "negative Darwin checks must fail";
    true;

  agentPlist = pkgs.writeText "org.garimpo.worker.agent.plist" (
    lib.generators.toPlist { escape = true; } darwinAgentSvc
  );
  daemonPlist = pkgs.writeText "org.garimpo.worker.daemon.plist" (
    lib.generators.toPlist { escape = true; } darwinDaemonSvc
  );
  dedicatedDaemonPlist = pkgs.writeText "org.garimpo.worker.dedicated.plist" (
    lib.generators.toPlist { escape = true; } darwinDedicatedSvc
  );

  pidWorker = pkgs.writeShellApplication {
    name = "garimpo-worker";
    runtimeInputs = [ pkgs.coreutils ];
    text = ''
      printf 'PID=%s\n' "$$"
      printf 'ARGV:'
      for arg in "$@"; do
        printf ' [%s]' "$arg"
      done
      printf '\n'
    '';
  };

  mockCaffeinate = pkgs.writeShellScript "mock-caffeinate" ''
    printf '%s\n' "$*" > "$GARIMPO_TEST_DIR/caffeinate.args.tmp"
    mv "$GARIMPO_TEST_DIR/caffeinate.args.tmp" "$GARIMPO_TEST_DIR/caffeinate.args"
  '';

  darwinAlwaysOnEval = assertAllPassed "darwin-always-on-runtime" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = pidWorker;
      preset = "dedicated";
      mode = "agent";
      serverUrl = "https://garimpo.tail174781.ts.net";
      caffeinatePath = toString mockCaffeinate;
    };
  });

  darwinMissingCaffeinateEval = assertAllPassed "darwin-missing-caffeinate" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = pidWorker;
      preset = "dedicated";
      mode = "agent";
      serverUrl = "https://garimpo.tail174781.ts.net";
      caffeinatePath = "/nonexistent/caffeinate";
    };
  });

  darwinDirCaffeinateEval = assertAllPassed "darwin-dir-caffeinate" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = pidWorker;
      preset = "dedicated";
      mode = "agent";
      serverUrl = "https://garimpo.tail174781.ts.net";
      caffeinatePath = toString pkgs.coreutils;
    };
  });

  darwinDedicatedLauncher = darwinLauncher darwinDedicatedSvc;
  darwinDedicatedOverrideLauncher = darwinLauncher darwinDedicatedOverrideSvc;
  darwinAlwaysOnLauncher =
    let
      agent = darwinAlwaysOnEval.config.launchd.user.agents.garimpo-worker;
    in
    darwinLauncher agent.serviceConfig;
  darwinMissingCaffeinateLauncher =
    let
      agent = darwinMissingCaffeinateEval.config.launchd.user.agents.garimpo-worker;
    in
    darwinLauncher agent.serviceConfig;
  darwinDirCaffeinateLauncher =
    let
      agent = darwinDirCaffeinateEval.config.launchd.user.agents.garimpo-worker;
    in
    darwinLauncher agent.serviceConfig;

  mockPmset = pkgs.writeShellScript "mock-pmset" ''
    if [ -e "$GARIMPO_TEST_DIR/pmset.fail" ]; then
      exit 1
    fi
    cat "$GARIMPO_TEST_DIR/pmset.out"
  '';

  mockIoreg = pkgs.writeShellScript "mock-ioreg" ''
    case " $* " in
      *" IOPMrootDomain "*)
        if [ -e "$GARIMPO_TEST_DIR/ioreg-power.fail" ]; then
          exit 1
        fi
        if [ -e "$GARIMPO_TEST_DIR/ioreg-power.out" ]; then
          cat "$GARIMPO_TEST_DIR/ioreg-power.out"
        else
          printf '+-o IOPMrootDomain  <class IOPMrootDomain>\n'
          printf '  | "IOPowerManagement" = {"ChildrenPowerState"=0,"DevicePowerState"=4,'
          printf '"CapabilityFlags"=2,"MaxPowerState"=4,"CurrentPowerState"=4}\n'
          printf '  | "System Capabilities" = 15\n'
        fi
        ;;
      *)
        if [ -e "$GARIMPO_TEST_DIR/ioreg.fail" ]; then
          exit 1
        fi
        cat "$GARIMPO_TEST_DIR/ioreg.out"
        ;;
    esac
  '';

  mockDarwinCustomGate = pkgs.writeShellScript "mock-darwin-custom" ''
    exit "$(cat "$GARIMPO_TEST_DIR/custom.rc")"
  '';

  darwinGateHarnessEval = assertAllPassed "darwin-gate-behavior" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      serverUrl = "https://garimpo.tail174781.ts.net";
      availabilityGate = {
        enable = true;
        inhibitFile = null;
        pmsetPath = toString mockPmset;
        ioregPath = toString mockIoreg;
        command = mockDarwinCustomGate;
        minIdleSeconds = 600;
        maxRootDiskPercent = null;
      };
    };
  });

  darwinGateLauncher =
    let
      agent = darwinGateHarnessEval.config.launchd.user.agents.garimpo-worker;
    in
    darwinLauncher agent.serviceConfig;

  darwinOffClusterEval = assertAllPassed "darwin-off-cluster" (evalDarwin {
    services.garimpo-worker = {
      enable = true;
      package = fakeWorker;
      serverUrl = "http://garimpo.tail174781.ts.net:50051";
      cacheUrl = "https://cache.tail174781.ts.net";
      bindInterface = "utun4";
      bindAddress = "100.64.0.10";
      caffeinatePerJob = true;
      resources = {
        nixCores = 4;
        nixMaxJobs = 1;
      };
    };
  });

  darwinOffClusterLauncher =
    let
      agent = darwinOffClusterEval.config.launchd.user.agents.garimpo-worker;
    in
    darwinLauncher agent.serviceConfig;

  darwinModuleCheck =
    assert darwinStaticAssertions;
    pkgs.runCommand "garimpo-darwin-module-check"
      {
        nativeBuildInputs = [
          pkgs.gnugrep
          pkgs.libxml2
        ];
      }
      ''
        echo "expect: generated launchd plists are well-formed XML with the required keys"
        xmllint --noout ${agentPlist}
        xmllint --noout ${daemonPlist}
        xmllint --noout ${dedicatedDaemonPlist}
        grep -qF '<string>org.garimpo.worker</string>' ${agentPlist}
        grep -qF '<string>Background</string>' ${agentPlist}
        grep -qF '<key>StartInterval</key>' ${agentPlist}
        grep -qF '<key>UserName</key>' ${daemonPlist}
        grep -qF '<string>_garimpo-worker</string>' ${daemonPlist}
        grep -qF '<string>Standard</string>' ${dedicatedDaemonPlist}
        grep -qF '<key>UserName</key>' ${dedicatedDaemonPlist}
        grep -qF -- '/usr/bin/caffeinate' ${darwinDedicatedLauncher}
        if grep -qF -- 'caffeinate' ${darwinDedicatedOverrideLauncher}; then
          echo "expected alwaysOn = false launcher not to invoke caffeinate" >&2
          exit 1
        fi

        caffeinate_dir="$TMPDIR/darwin-caffeinate"
        caffeinate_home="$TMPDIR/darwin-caffeinate-home"
        mkdir -p "$caffeinate_dir" "$caffeinate_home"
        result="$(
          GARIMPO_TEST_DIR="$caffeinate_dir" HOME="$caffeinate_home" ${darwinAlwaysOnLauncher}
        )"
        grep -qF -- '--max-concurrency] [2]' <<<"$result"
        worker_pid="$(awk -F= '/^PID=/{print $2; exit}' <<<"$result")"
        if [[ ! "$worker_pid" =~ ^[0-9]+$ ]]; then
          echo "expected numeric worker PID, got: $worker_pid" >&2
          exit 1
        fi
        for ((i = 0; i < 50; i++)); do
          if [ -f "$caffeinate_dir/caffeinate.args" ]; then
            break
          fi
          sleep 0.1
        done
        if [ ! -f "$caffeinate_dir/caffeinate.args" ]; then
          echo "expected mock caffeinate to record its arguments" >&2
          exit 1
        fi
        caffeinate_args="$(cat "$caffeinate_dir/caffeinate.args")"
        if [ "$caffeinate_args" != "-s -i -w $worker_pid" ]; then
          echo "expected caffeinate args '-s -i -w $worker_pid', got: $caffeinate_args" >&2
          exit 1
        fi

        if HOME="$caffeinate_home" ${darwinMissingCaffeinateLauncher} >/dev/null 2>&1; then
          echo "expected alwaysOn launcher to fail closed when caffeinate is missing" >&2
          exit 1
        fi
        if HOME="$caffeinate_home" ${darwinDirCaffeinateLauncher} >/dev/null 2>&1; then
          echo "expected alwaysOn launcher to fail closed when caffeinatePath is a directory" >&2
          exit 1
        fi

        test_dir="$TMPDIR/darwin-gate"
        fake_home="$TMPDIR/home"
        mkdir -p "$test_dir" "$fake_home"
        printf '0\n' > "$test_dir/custom.rc"

        result="$(GARIMPO_TEST_DIR="$test_dir" HOME="$fake_home" ${darwinGateLauncher})"
        grep -qF -- '--server] [https://garimpo.tail174781.ts.net]' <<<"$result"
        grep -qF -- '--gate-cmd]' <<<"$result"
        grep -qF -- '--nix-gc-trigger-disk-percent] [75]' <<<"$result"
        grep -qF -- '--nix-gc-target-disk-percent] [70]' <<<"$result"
        grep -qF -- 'GARIMPO_WORKER_NIX_CORES=4' <<<"$result"
        grep -qF -- 'GARIMPO_WORKER_NIX_MAX_JOBS=1' <<<"$result"
        grep -qF -- '--nix-cores] [4]' <<<"$result"
        grep -qF -- '--nix-max-jobs] [1]' <<<"$result"
        test -d "$fake_home/Library/Application Support/garimpo-worker"

        off_cluster_home="$TMPDIR/off-cluster-home"
        mkdir -p "$off_cluster_home"
        off_cluster_out="$(HOME="$off_cluster_home" ${darwinOffClusterLauncher})"
        for wanted in \
          "[--nix-cores] [4]" \
          "[--nix-max-jobs] [1]" \
          "[--cache-url] [https://cache.tail174781.ts.net]" \
          "[--bind-interface] [utun4]" \
          "[--bind-address] [100.64.0.10]" \
          "[--caffeinate-per-job] [/usr/bin/caffeinate]" \
          "GARIMPO_WORKER_CACHE_URL=https://cache.tail174781.ts.net"; do
          if ! grep -qF -- "$wanted" <<<"$off_cluster_out"; then
            echo "expected $wanted in off-cluster launcher output: $off_cluster_out" >&2
            exit 1
          fi
        done

        darwin_gate_cmd="$(awk -F= '/^GARIMPO_WORKER_GATE_CMD=/{print $2; exit}' <<<"$result")"
        if [ -z "$darwin_gate_cmd" ] || [ ! -x "$darwin_gate_cmd" ]; then
          echo "expected executable GARIMPO_WORKER_GATE_CMD, got: $darwin_gate_cmd" >&2
          exit 1
        fi

        printf "Now drawing from 'Battery Power'\nAC Power adapter: none\n" > "$test_dir/pmset.out"
        printf '    "HIDIdleTime" = 900000000000\n' > "$test_dir/ioreg.out"
        if err="$(
          GARIMPO_TEST_DIR="$test_dir" GARIMPO_GATE_STRUCTURED=1 "$darwin_gate_cmd" 2>&1
        )"; then
          echo "expected battery veto despite an 'AC Power' pmset line" >&2
          exit 1
        fi
        if [ "$err" != "$(printf 'power\ton battery power')" ]; then
          echo "expected structured power veto, got: $err" >&2
          exit 1
        fi

        printf "Now drawing from 'AC Power'\n" > "$test_dir/pmset.out"
        printf '    "HIDIdleTime" = garbage\n' > "$test_dir/ioreg.out"
        if GARIMPO_TEST_DIR="$test_dir" "$darwin_gate_cmd" 2>/dev/null; then
          echo "expected corrupt HIDIdleTime to fail closed, not as 0" >&2
          exit 1
        fi

        printf "Now drawing from 'AC Power'\n" > "$test_dir/pmset.out"
        printf '    "HIDIdleTime" = 120000000000\n' > "$test_dir/ioreg.out"
        if err="$(
          GARIMPO_TEST_DIR="$test_dir" GARIMPO_GATE_STRUCTURED=1 "$darwin_gate_cmd" 2>&1
        )"; then
          echo "expected active-user veto (120s idle < 600s)" >&2
          exit 1
        fi
        if [ "$err" != "$(printf 'idle\tuser active (idle 120s, minimum 600s)')" ]; then
          echo "expected structured idle veto, got: $err" >&2
          exit 1
        fi

        printf '    "HIDIdleTime" = 900000000000\n' > "$test_dir/ioreg.out"
        touch "$test_dir/pmset.fail"
        if GARIMPO_TEST_DIR="$test_dir" "$darwin_gate_cmd" 2>/dev/null; then
          echo "expected pmset failure to fail closed" >&2
          exit 1
        fi
        rm -f "$test_dir/pmset.fail"

        echo "expect: high HIDIdleTime on AC is insufficient in Dark Wake"
        printf "Now drawing from 'AC Power'\n" > "$test_dir/pmset.out"
        printf '    "HIDIdleTime" = 900000000000\n' > "$test_dir/ioreg.out"

        expect_power_veto() {
          local expected="$1" err
          if err="$(
            GARIMPO_TEST_DIR="$test_dir" GARIMPO_GATE_STRUCTURED=1 "$darwin_gate_cmd" 2>&1
          )"; then
            echo "expected power veto: $expected" >&2
            exit 1
          fi
          if [ "$err" != "$(printf 'power\t%s' "$expected")" ]; then
            echo "expected power veto: $expected, got: $err" >&2
            exit 1
          fi
        }

        power_sample() {
          {
            printf '+-o IOPMrootDomain  <class IOPMrootDomain>\n'
            printf '  | "System Capabilities" = %s\n' "$1"
            printf '  | "IOPowerManagement" = '
            printf '{"CapabilityFlags"=%s,"MaxPowerState"=4,"CurrentPowerState"=%s}\n' "$2" "$3"
          } > "$test_dir/ioreg-power.out"
        }

        power_sample 9 2 4
        expect_power_veto "macOS host is sleeping (Dark Wake)"
        GARIMPO_TEST_DIR="$test_dir" GARIMPO_GATE_MODE=running "$darwin_gate_cmd"
        power_sample 15 0 3
        expect_power_veto "macOS host is sleeping (Dark Wake)"
        power_sample 15 2 2
        expect_power_veto "macOS host is sleeping or transitioning to sleep"
        for flags in 0 4294967298 garbage; do
          power_sample 15 "$flags" 4
          expect_power_veto "macOS power state unavailable"
        done
        for state in 5 4oops '4,"DesiredPowerState"=2' '4,"CurrentPowerState"=3'; do
          power_sample 15 2 "$state"
          expect_power_veto "macOS power state unavailable"
        done
        power_sample 15 2 4
        sed -i '/System Capabilities/d' "$test_dir/ioreg-power.out"
        expect_power_veto "macOS power state unavailable"
        power_sample 15 2 4
        head -c 1048577 /dev/zero | tr '\0' x >> "$test_dir/ioreg-power.out"
        expect_power_veto "macOS power state unavailable"
        touch "$test_dir/ioreg-power.fail"
        expect_power_veto "macOS power state unavailable"
        rm -f "$test_dir/ioreg-power.fail" "$test_dir/ioreg-power.out"

        printf '1\n' > "$test_dir/custom.rc"
        if GARIMPO_TEST_DIR="$test_dir" "$darwin_gate_cmd" 2>/dev/null; then
          echo "expected custom gate hook veto" >&2
          exit 1
        fi
        printf '0\n' > "$test_dir/custom.rc"

        echo "expect: AC power and top-level HIDIdleTime >= 600s pass the gate,"
        echo "  ignoring HIDIdleTime=0 nested in IOHIDParameters"
        {
          printf '  |   "IOHIDParameters" = {"HIDIdleTime"=0, "HIDKeyRepeat"=33333333}\n'
          printf '  |   "HIDIdleTime" = 900000000000\n'
        } > "$test_dir/ioreg.out"
        GARIMPO_TEST_DIR="$test_dir" "$darwin_gate_cmd"

        budgeted_home="$(mktemp -d)"
        argv="$(HOME="$budgeted_home" ${darwinBudgetedLaunch} | head -n 1)"
        pause="$budgeted_home/Library/Application Support/garimpo-worker/pause"
        for wanted in \
          "[--budget-cores-millicores] [4000] [--budget-memory-mib] [8192]" \
          "[--present-budget-cores-millicores] [0] [--present-budget-memory-mib] [0]" \
          "[--pause-file] [$pause]"; do
          if ! grep -qF -- "$wanted" <<<"$argv"; then
            echo "expected $wanted in: $argv" >&2
            exit 1
          fi
        done
        HOME="$budgeted_home" ${darwinBudgetedCtl} pause
        if [ ! -e "$pause" ] || [ -s "$pause" ]; then
          echo "expected an empty pause file" >&2
          exit 1
        fi
        HOME="$budgeted_home" ${darwinBudgetedCtl} pause 2h
        left=$(($(cat "$pause") - $(date +%s)))
        if [ "$left" -lt 7100 ] || [ "$left" -gt 7200 ]; then
          echo "expected a pause of 2 hours, got $left s" >&2
          exit 1
        fi
        for bad in "pause 0h" "pause 2" "pause 1h 2h" "resume now" "stop"; do
          read -ra words <<<"$bad"
          if HOME="$budgeted_home" ${darwinBudgetedCtl} "''${words[@]}" 2>/dev/null; then
            echo "expected garimpo-worker-ctl to refuse: $bad" >&2
            exit 1
          fi
        done

        workstation_launcher=${darwinLauncher darwinWorkstationSvc}
        grep -qF -- '--caffeinate-per-job' "$workstation_launcher"
        grep -qF -- '/usr/bin/caffeinate' "$workstation_launcher"
        workstation_gate_cmd="$(
          awk -F= '/^GARIMPO_WORKER_GATE_CMD=/{print $2; exit}' <<<"$(
            HOME="$fake_home" "$workstation_launcher" 2>/dev/null || true
          )"
        )"
        if [ -z "$workstation_gate_cmd" ]; then
          grep -qF -- 'GARIMPO_WORKER_GATE_CMD=' "$workstation_launcher"
        fi

        touch "$out"
      '';

  nixosChecks =
    let
      nixosAssertionStubModule =
        { lib, ... }:
        {
          options = {
            assertions = lib.mkOption {
              type = lib.types.listOf lib.types.unspecified;
              default = [ ];
            };
            networking.hostName = lib.mkOption {
              type = lib.types.str;
              default = "test-host";
            };
            time.timeZone = lib.mkOption {
              type = lib.types.nullOr lib.types.str;
              default = null;
            };
            nix = {
              enable = lib.mkOption {
                type = lib.types.bool;
                default = true;
              };
              settings = lib.mkOption {
                type = lib.types.attrsOf lib.types.anything;
                default = { };
              };
              package = lib.mkOption {
                type = lib.types.package;
                default = pkgs.nix;
              };
              extraOptions = lib.mkOption {
                type = lib.types.lines;
                default = "";
              };
            };
            users = lib.mkOption {
              type = lib.types.attrsOf lib.types.anything;
              default = { };
            };
            systemd = lib.mkOption {
              type = lib.types.attrsOf lib.types.anything;
              default = { };
            };
            environment = lib.mkOption {
              type = lib.types.attrsOf lib.types.anything;
              default = { };
            };
          };
        };

      evalNixosAssertion =
        module:
        lib.evalModules {
          specialArgs = { inherit pkgs; };
          modules = [
            nixosAssertionStubModule
            self.nixosModules.garimpo-worker
            module
          ];
        };

      evalNixos =
        module:
        nixpkgs.lib.nixosSystem {
          system = null;
          inherit pkgs;
          modules = [
            self.nixosModules.garimpo-worker
            (
              { lib, ... }:
              {
                networking.hostName = "test-host";
                fileSystems."/" = {
                  device = "/dev/null";
                  fsType = "ext4";
                };
                boot.loader.grub.enable = false;
                system.stateVersion = lib.trivial.release;
              }
            )
            module
          ];
        };

      nixosDefaultPkgEval = assertAllPassed "nixos-default-pkg" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          serverUrl = "https://garimpo.tail174781.ts.net";
        };
      });

      nixosAlwaysOnEval = assertAllPassed "nixos-always-on" (evalNixos {
        services.garimpo-worker = {
          caches = [ testCache ];
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          labels = [
            "nix"
            "x86_64-linux"
          ];
          tokenFile = "/run/secrets/garimpo-worker-token";
          maxConcurrency = 2;
        };
      });

      nixosCacheOverrideEval = assertAllPassed "nixos-cache-override" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          caches = [ testCache ];
        };
        nix.settings = {
          narinfo-cache-negative-ttl = 60;
          fallback = false;
        };
      });

      nixosDisabledWithCachesEval = assertAllPassed "nixos-disabled-with-caches" (evalNixos {
        services.garimpo-worker = {
          enable = false;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          caches = [ testCache ];
        };
      });

      nixosDesktopEval = assertAllPassed "nixos-desktop" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          name = "nixos-offhours-1";
          tokenFile = "/run/secrets/garimpo-worker-token";
          rootlessPodman.enable = true;
          resources = {
            cpuWeight = 10;
            cpuQuota = "1600%";
            ioSchedulingClass = "idle";
            memoryHigh = "24G";
            memoryMax = "32G";
            memorySwapMax = "0";
            oomScoreAdjust = 500;
          };
          availabilityGate = {
            enable = true;
            conflictUnits = [ "borgmatic.service" ];
            timeWindow = {
              enable = true;
              timezone = "America/Sao_Paulo";
              start = "00:30";
              end = "06:55";
            };
            vetoProcesses = {
              exact = [
                "obs"
                "reaper"
              ];
              pattern = [
                "steamwebhelper"
                "gamescope"
              ];
            };
            nvidia.enable = true;
            minAvailableMemoryGiB = 16;
            maxRootDiskPercent = 75;
          };
          schedule.enable = true;
        };
      });

      nixosAssertionBaselineEval = assertAllPassed "nixos-assertion-baseline" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
        };
      });

      nixosNegativeChecks = [
        (assertSomeFailed "nixos-deploy-with-cache" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.test";
            caches = [ testCache ];
            labels = [ "deploy" ];
          };
        }))
        (assertSomeFailed "nixos-missing-server-url" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
          };
        }))
        (assertSomeFailed "nixos-store-token" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            tokenFile = "${builtins.storeDir}/leaked-secret";
          };
        }))
        (assertSomeFailed "nixos-double-slash-store-token" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            tokenFile = "/${builtins.storeDir}/leaked-secret";
          };
        }))
        (assertSomeFailed "nixos-traversal-store-token" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            tokenFile = "/run/..${builtins.storeDir}/leaked-secret";
          };
        }))
        (assertSomeFailed "nixos-bad-url" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "ftp://garimpo.invalid";
          };
        }))
        (assertSomeFailed "nixos-root-user" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            user = "root";
          };
        }))
        (assertSomeFailed "nixos-uid-zero-user" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            user = "0";
          };
        }))
        (assertSomeFailed "nixos-gid-zero-group" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            group = "0";
          };
        }))
        (assertSomeFailed "nixos-root-statedir" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            stateDir = "/";
          };
        }))
        (assertSomeFailed "nixos-home-statedir" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            stateDir = "/home/garimpo-worker";
          };
        }))
        (assertSomeFailed "nixos-tmp-inhibit" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              inhibitFile = "/tmp/garimpo-inhibit";
            };
          };
        }))
        (assertSomeFailed "nixos-mem-high-above-max" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            resources.memoryHigh = "24G";
          };
        }))
        (assertSomeFailed "nixos-low-subuid" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            rootlessPodman = {
              enable = true;
              subUidStart = 1000;
            };
          };
        }))
        (assertSomeFailed "nixos-small-subuid-count" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            rootlessPodman = {
              enable = true;
              subUidCount = 1024;
            };
          };
        }))
        (assertSomeFailed "nixos-bad-cpu-quota" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            resources.cpuQuota = "16cores";
          };
        }))
        (assertSomeFailed "nixos-empty-window" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              timeWindow = {
                enable = true;
                start = "06:00";
                end = "06:00";
              };
            };
          };
        }))
        (assertSomeFailed "nixos-exact-proc-too-long" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              vetoProcesses.exact = [ "sixteen-char-nam" ];
            };
          };
        }))
        (assertSomeFailed "nixos-empty-inhibit-pattern" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              inhibitPattern = "";
            };
          };
        }))
        (assertSomeFailed "nixos-bad-nvidia-device" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              nvidia = {
                enable = true;
                devices = [ "/dev/" ];
              };
            };
          };
        }))
        (assertSomeFailed "nixos-empty-on-calendar" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            schedule = {
              enable = true;
              onCalendar = [ "" ];
            };
          };
        }))
        (assertSomeFailed "nixos-clobber-rust-log" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            environment.RUST_LOG = "debug";
          };
        }))
        (assertSomeFailed "nixos-clobber-xdg-runtime-dir" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            rootlessPodman.enable = true;
            environment.XDG_RUNTIME_DIR = "/var/run/custom";
          };
        }))
        (assertSomeFailed "nixos-empty-gate" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              inhibitFile = null;
              checkSystemdInhibit = false;
            };
          };
        }))
        (assertSomeFailed "nixos-relative-gate-command" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              command = "relative/gate.sh";
            };
          };
        }))
        (assertSomeFailed "nixos-lease-disk-above-stop" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            availabilityGate = {
              enable = true;
              maxRootDiskPercent = 85;
              leaseMaxRootDiskPercent = 85;
            };
          };
        }))
        (assertSomeFailed "nixos-nix-gc-min-above-max" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            nixGc = {
              minFreeGiB = 48;
              maxFreeGiB = 48;
            };
          };
        }))
        (assertSomeFailed "nixos-nix-gc-target-above-trigger" (evalNixosAssertion {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            nixGc = {
              triggerDiskPercent = 75;
              targetDiskPercent = 75;
            };
          };
        }))
      ];

      nixosPathGateEval = assertAllPassed "nixos-path-gate" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          availabilityGate = {
            enable = true;
            inhibitFile = null;
            checkSystemdInhibit = false;
            command = ./common.nix;
          };
        };
      });

      nixosDedicatedPresetEval = assertAllPassed "nixos-preset-dedicated" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          preset = "dedicated";
          serverUrl = "https://garimpo.tail174781.ts.net";
          tokenFile = "/run/secrets/garimpo-worker-token";
        };
      });

      nixosDedicatedOverrideEval = assertAllPassed "nixos-dedicated-override" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          preset = "dedicated";
          maxConcurrency = 4;
          resources.cpuWeight = 50;
          availabilityGate.enable = true;
          serverUrl = "https://garimpo.tail174781.ts.net";
        };
      });

      nixosWorkstationPresetEval = assertAllPassed "nixos-preset-workstation" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          preset = "workstation";
          serverUrl = "https://garimpo.tail174781.ts.net";
          tokenFile = "/run/secrets/garimpo-worker-token";
        };
      });

      nixosWorkstationOverrideEval = assertAllPassed "workstation-override" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          preset = "workstation";
          availabilityGate.maxRootDiskPercent = 75;
          resources.nice = 5;
          serverUrl = "https://garimpo.tail174781.ts.net";
        };
      });

      nixosBudgetedEval = assertAllPassed "nixos-budgeted" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          preset = "workstation";
          serverUrl = "http://garimpo.test:50051";
          owner = "alice";
          ownerBudgets = {
            away = {
              cores = 24;
              memoryMiB = 40960;
              maxJobs = 4;
            };
            present = {
              cores = 8;
              memoryMiB = 12288;
            };
          };
          pressure.diskUsedPercent = {
            hold = 70;
            shed = 90;
          };
        };
      });

      nixosBudgetedOnlyEval = assertAllPassed "nixos-budgeted-only" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "http://garimpo.test:50051";
          owner = "alice";
          ownerBudgets.away = smallAway;
        };
      });

      nixosIdleOverrideEval = assertAllPassed "nixos-idle-override" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          preset = "workstation";
          serverUrl = "http://garimpo.test:50051";
          ownerBudgets.away = smallAway;
          resources = {
            cpuWeight = "idle";
            cpuSchedulingPolicy = "idle";
            ioSchedulingClass = "idle";
            nice = 19;
          };
        };
      });

      nixosDedicatedBudgetedEval = assertAllPassed "nixos-dedicated-budgeted" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          preset = "dedicated";
          serverUrl = "http://garimpo.test:50051";
          ownerBudgets.away = smallAway;
        };
      });

      nixosNixConfig =
        nix:
        (evalNixos {
          inherit nix;
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
          };
        }).config.nix;
      cgroupsFeature = "extra-experimental-features = cgroups";
      hostFeatures = [
        "nix-command"
        "flakes"
      ];
      nixosHostFeaturesNix = nixosNixConfig {
        settings.experimental-features = hostFeatures;
        extraOptions = lib.mkAfter "experimental-features = nix-command flakes";
      };
      nixosCgroupsOffNix = nixosNixConfig { settings.use-cgroups = false; };
      nixosNoFeatureNixes = map (extraOptions: nixosNixConfig { inherit extraOptions; }) [
        (lib.mkForce "")
        (lib.mkForce "# ${cgroupsFeature}")
        (lib.mkOrder 3000 "experimental-features = nix-command flakes")
      ];
      nixosWithoutNixNix =
        (evalNixos {
          services.garimpo-worker = {
            enable = true;
            enableNix = false;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
          };
        }).config.nix;

      nixosAlwaysOnCfg = nixosAlwaysOnEval.config;
      nixosAlwaysOnSvc = nixosAlwaysOnCfg.systemd.services.garimpo-worker;
      nixosAlwaysOnSlice = nixosAlwaysOnCfg.systemd.slices.garimpo-worker.sliceConfig;
      nixosCacheOverrideCfg = nixosCacheOverrideEval.config;
      nixosDisabledWithCachesCfg = nixosDisabledWithCachesEval.config;

      nixosDesktopCfg = nixosDesktopEval.config;
      nixosDesktopSvc = nixosDesktopCfg.systemd.services.garimpo-worker;
      nixosDesktopSlice = nixosDesktopCfg.systemd.slices.garimpo-worker.sliceConfig;

      nixosDedicatedCfg = nixosDedicatedPresetEval.config;
      nixosDedicatedSvc = nixosDedicatedCfg.systemd.services.garimpo-worker;
      nixosDedicatedSlice = nixosDedicatedCfg.systemd.slices.garimpo-worker.sliceConfig;

      nixosDedicatedOverrideCfg = nixosDedicatedOverrideEval.config;
      nixosDedicatedOverrideSvc = nixosDedicatedOverrideCfg.systemd.services.garimpo-worker;
      nixosDedicatedOverrideSlice =
        let
          slice = nixosDedicatedOverrideCfg.systemd.slices.garimpo-worker;
        in
        slice.sliceConfig;

      nixosWorkstationCfg = nixosWorkstationPresetEval.config;
      nixosWorkstationSvc = nixosWorkstationCfg.systemd.services.garimpo-worker;
      nixosWorkstationSlice = nixosWorkstationCfg.systemd.slices.garimpo-worker.sliceConfig;

      nixosWorkstationOverrideCfg = nixosWorkstationOverrideEval.config;
      nixosWorkstationOverrideSvc = nixosWorkstationOverrideCfg.systemd.services.garimpo-worker;
      nixosWorkstationOverrideSlice =
        nixosWorkstationOverrideCfg.systemd.slices.garimpo-worker.sliceConfig;

      nixosBudgetedCfg = nixosBudgetedEval.config;
      nixosBudgetedSvc = nixosBudgetedCfg.systemd.services.garimpo-worker;
      nixosBudgetedDaemon = nixosBudgetedCfg.systemd.services.garimpo-nix-daemon.serviceConfig;
      nixosBudgetedTmpfiles = nixosBudgetedCfg.systemd.tmpfiles.rules;
      nixosBudgetedSlices = nixosBudgetedCfg.systemd.slices;

      nixosBudgetedOnlyCfg = nixosBudgetedOnlyEval.config;
      nixosBudgetedOnlyServices = nixosBudgetedOnlyCfg.systemd.services;
      nixosBudgetedOnlySvc = nixosBudgetedOnlyServices.garimpo-worker.serviceConfig;
      nixosBudgetedOnlyDaemon = nixosBudgetedOnlyServices.garimpo-nix-daemon.serviceConfig;
      nixosBudgetedOnlySlices = nixosBudgetedOnlyCfg.systemd.slices;

      nixosIdleOverrideCfg = nixosIdleOverrideEval.config;
      nixosIdleOverrideServices = nixosIdleOverrideCfg.systemd.services;
      nixosIdleOverrideSvc = nixosIdleOverrideServices.garimpo-worker.serviceConfig;
      nixosIdleOverrideDaemon = nixosIdleOverrideServices.garimpo-nix-daemon.serviceConfig;
      nixosIdleOverrideSlices = nixosIdleOverrideCfg.systemd.slices;

      dedicatedBudgetedCfg = nixosDedicatedBudgetedEval.config;
      dedicatedBudgetedServices = dedicatedBudgetedCfg.systemd.services;
      dedicatedBudgetedSvc = dedicatedBudgetedServices.garimpo-worker.serviceConfig;
      dedicatedBudgetedDaemon = dedicatedBudgetedServices.garimpo-nix-daemon.serviceConfig;
      dedicatedBudgetedSlices = dedicatedBudgetedCfg.systemd.slices;
      gateSvc = gateHarnessEval.config.systemd.services.garimpo-worker.serviceConfig;

      nixosBudgetFailures = map (
        settings:
        assertSomeFailed "nixos-bad-budget" (evalNixosAssertion {
          services.garimpo-worker = lib.recursiveUpdate {
            enable = true;
            package = fakeWorker;
            serverUrl = "http://garimpo.test:50051";
          } settings;
        })
      ) badBudgets;

      nixosBatchSettings = {
        enable = true;
        package = fakeWorker;
        preset = "workstation";
        serverUrl = "http://garimpo.test:50051";
        ownerBudgets.away = smallAway;
        batch = {
          enable = true;
          images = [ "ghcr.io/lorenzolfm/garimpo-mutants:main" ];
          registryAuthFile = "/run/secrets/registry-auth";
        };
      };
      nixosBatchCfg =
        (assertAllPassed "nixos-batch" (evalNixos {
          services.garimpo-worker = nixosBatchSettings;
        })).config;
      nixosBatchPodman = nixosBatchCfg.systemd.services.garimpo-batch.serviceConfig;
      nixosBatchImages = nixosBatchCfg.systemd.services.garimpo-batch-images.serviceConfig;

      nixosAssertionBatchBaselinePasses =
        (assertAllPassed "nixos-batch-assertion-baseline" (evalNixosAssertion {
          services.garimpo-worker = nixosBatchSettings;
        })).config.services.garimpo-worker.batch.enable;

      nixosBatchFailures =
        map
          (
            settings:
            assertSomeFailed "nixos-bad-batch" (evalNixosAssertion {
              services.garimpo-worker = lib.recursiveUpdate nixosBatchSettings settings;
            })
          )
          [
            { ownerBudgets.away = null; }
            { rootlessPodman.enable = true; }
            { batch.maxMemoryMiB = 8193; }
            { batch.maxCpuMillicores = 4001; }
            { batch.stateDir = "/home/alice/batch"; }
            { batch.stateDir = "/var/lib/garimpo-worker/batch"; }
            { batch.images = [ "ghcr.io/lorenzolfm/garimpo-mutants" ]; }
            { batch.registryAuthFile = "/nix/store/auth.json"; }
          ];

      nixosDefaultPkgName = nixosDefaultPkgEval.config.services.garimpo-worker.package.pname;

      nixosStaticAssertions =
        assert hasCache nixosAlwaysOnCfg;
        assert lib.assertMsg (
          nixosAlwaysOnCfg.nix.settings.narinfo-cache-negative-ttl == 0
        ) "nixos non-empty caches must default narinfo-cache-negative-ttl to 0";
        assert lib.assertMsg (
          nixosAlwaysOnCfg.nix.settings.fallback == true
        ) "nixos non-empty caches must default fallback to true";
        assert lib.assertMsg (
          !(nixosDesktopCfg.nix.settings ? narinfo-cache-negative-ttl)
        ) "nixos empty caches must omit narinfo-cache-negative-ttl";
        assert lib.assertMsg (
          !(nixosDesktopCfg.nix.settings ? fallback)
        ) "nixos empty caches must omit fallback";
        assert hasCache nixosCacheOverrideCfg;
        assert lib.assertMsg (
          nixosCacheOverrideCfg.nix.settings.narinfo-cache-negative-ttl == 60
        ) "nixos explicit host narinfo-cache-negative-ttl must override lib.mkDefault";
        assert lib.assertMsg (
          nixosCacheOverrideCfg.nix.settings.fallback == false
        ) "nixos explicit host fallback must override lib.mkDefault";
        assert lib.assertMsg (
          !(nixosDisabledWithCachesCfg.nix.settings ? extra-substituters)
        ) "disabled nixos worker must not set extra-substituters";
        assert lib.assertMsg (
          !(nixosDisabledWithCachesCfg.nix.settings ? narinfo-cache-negative-ttl)
        ) "disabled nixos worker must not set narinfo-cache-negative-ttl";
        assert lib.assertMsg (
          !(nixosDisabledWithCachesCfg.nix.settings ? fallback)
        ) "disabled nixos worker must not set fallback";
        assert lib.all lib.id nixosBudgetFailures;
        assert nixosAssertionBatchBaselinePasses;
        assert lib.all lib.id nixosBatchFailures;
        assert lib.assertMsg (
          nixosBatchPodman.PrivateNetwork
          && nixosBatchPodman.ProtectHome
          && nixosBatchPodman.Slice == "garimpo-worker.slice"
          && nixosBatchPodman.CPUSchedulingPolicy == "other"
          && nixosBatchPodman.IOSchedulingClass == "best-effort"
          && nixosBatchPodman.Nice == 10
          && lib.elem "-/run/secrets/registry-auth" nixosBatchPodman.InaccessiblePaths
          && nixosBatchImages.LoadCredential == [ "registry-auth:/run/secrets/registry-auth" ]
          && !(nixosBudgetedCfg.systemd.services ? garimpo-batch)
        ) "batch runs must get no network, no home and no registry credential";
        assert lib.assertMsg (
          nixosBudgetedSlices.garimpo.sliceConfig.CPUWeight == 10
          && nixosBudgetedSlices.garimpo.sliceConfig.IOWeight == 10
          && nixosBudgetedSlices.garimpo-worker.sliceConfig.CPUWeight == 10
          && nixosBudgetedSlices.garimpo-worker.sliceConfig.IOWeight == 10
          && nixosBudgetedSlices.garimpo-worker.sliceConfig.MemoryHigh == "40960M"
          && nixosBudgetedSlices.garimpo-worker.sliceConfig.MemoryMax == "51200M"
        ) "a budgeted worker must yield the CPU at the top slice and cap memory by its budget";
        assert lib.assertMsg (
          nixosBudgetedDaemon.Slice == "garimpo-worker.slice"
          && nixosBudgetedDaemon.CPUSchedulingPolicy == "other"
          && nixosBudgetedDaemon.IOSchedulingClass == "best-effort"
          && nixosBudgetedDaemon.Nice == 10
          && nixosBudgetedSvc.serviceConfig.CPUSchedulingPolicy == "other"
          && nixosBudgetedSvc.serviceConfig.IOSchedulingClass == "best-effort"
          && nixosBudgetedSvc.serviceConfig.Nice == 10
          && nixosBudgetedSvc.environment.NIX_REMOTE == "unix:///run/garimpo-nix-daemon/socket"
          && lib.elem "-/nix/var/nix/daemon-socket" nixosBudgetedSvc.serviceConfig.InaccessiblePaths
          && nixosBudgetedCfg.nix.daemonCPUSchedPolicy == "other"
        ) "a budgeted worker must build through its own low-priority Nix daemon";
        assert lib.assertMsg (
          nixosBudgetedOnlySlices.garimpo.sliceConfig.CPUWeight == 10
          && nixosBudgetedOnlySlices.garimpo.sliceConfig.IOWeight == 10
          && nixosBudgetedOnlySlices.garimpo-worker.sliceConfig.CPUWeight == 10
          && nixosBudgetedOnlySlices.garimpo-worker.sliceConfig.IOWeight == 10
          && nixosBudgetedOnlyDaemon.CPUSchedulingPolicy == "other"
          && nixosBudgetedOnlyDaemon.IOSchedulingClass == "best-effort"
          && nixosBudgetedOnlyDaemon.Nice == 10
          && nixosBudgetedOnlySvc.CPUSchedulingPolicy == "other"
          && nixosBudgetedOnlySvc.IOSchedulingClass == "best-effort"
          && nixosBudgetedOnlySvc.Nice == 10
        ) "ownerBudgets.away must apply low cgroup weights and normal scheduling without preset";
        assert lib.assertMsg (
          nixosIdleOverrideSlices.garimpo.sliceConfig.CPUWeight == "idle"
          && nixosIdleOverrideSlices.garimpo-worker.sliceConfig.CPUWeight == "idle"
          && nixosIdleOverrideSvc.CPUSchedulingPolicy == "idle"
          && nixosIdleOverrideSvc.IOSchedulingClass == "idle"
          && nixosIdleOverrideSvc.Nice == 19
          && nixosIdleOverrideDaemon.CPUSchedulingPolicy == "idle"
          && nixosIdleOverrideDaemon.IOSchedulingClass == "idle"
          && nixosIdleOverrideDaemon.Nice == 19
        ) "idle cgroup weight and scheduling classes must remain available as explicit overrides";
        assert lib.assertMsg (
          dedicatedBudgetedSlices.garimpo.sliceConfig.CPUWeight == 100
          && dedicatedBudgetedSlices.garimpo.sliceConfig.IOWeight == 100
          && dedicatedBudgetedSlices.garimpo-worker.sliceConfig.CPUWeight == 100
          && dedicatedBudgetedSlices.garimpo-worker.sliceConfig.IOWeight == 100
          && dedicatedBudgetedDaemon.CPUSchedulingPolicy == "other"
          && dedicatedBudgetedDaemon.IOSchedulingClass == "best-effort"
          && dedicatedBudgetedDaemon.Nice == 0
          && dedicatedBudgetedSvc.CPUSchedulingPolicy == "other"
          && dedicatedBudgetedSvc.IOSchedulingClass == "best-effort"
          && dedicatedBudgetedSvc.Nice == 0
        ) "dedicated preset must keep full priority even with ownerBudgets.away";
        assert lib.assertMsg (
          let
            worker = nixosBudgetedCfg.services.garimpo-worker;
          in
          worker.availabilityGate.maxRootDiskPercent == null
          && worker.nixGc.triggerDiskPercent == 65
          && lib.elem "d /run/garimpo-worker 0755 alice root -" nixosBudgetedTmpfiles
        ) "with budgets, pressure replaces the disk gate and the owner owns the pause directory";
        assert lib.assertMsg (
          !(nixosWorkstationCfg.systemd.services ? garimpo-nix-daemon)
          && !(nixosWorkstationSvc.environment ? NIX_REMOTE)
          && nixosWorkstationCfg.systemd.slices.garimpo.sliceConfig.CPUWeight == 10
        ) "a workstation without budgets must keep its gate and the host's Nix daemon";
        assert lib.assertMsg (
          nixosHostFeaturesNix.settings.use-cgroups
          && nixosHostFeaturesNix.settings.experimental-features == hostFeatures
          && lib.hasSuffix cgroupsFeature (lib.trim nixosHostFeaturesNix.extraOptions)
        ) "use-cgroups must add the cgroups feature after every feature the host sets";
        assert lib.assertMsg (
          !nixosCgroupsOffNix.settings.use-cgroups
        ) "a host must be able to turn use-cgroups off without mkForce";
        assert lib.assertMsg (lib.all (
          nix: !nix.settings.use-cgroups
        ) nixosNoFeatureNixes) "use-cgroups must stay off when the host drops the cgroups feature";
        assert lib.assertMsg (
          !(nixosWithoutNixNix.settings ? use-cgroups)
          && !lib.hasInfix cgroupsFeature nixosWithoutNixNix.extraOptions
        ) "enableNix = false must leave the host's cgroups settings alone";
        assert lib.assertMsg (
          nixosDefaultPkgName == "garimpo-worker"
        ) "default package must be garimpo-worker";
        assert lib.assertMsg nixosAlwaysOnCfg.users.users.garimpo-worker.isSystemUser
          "worker user must be a system user";
        assert lib.assertMsg (
          nixosAlwaysOnSlice.CPUWeight == 100
        ) "dedicated always-on CPUWeight must default to 100";
        assert lib.assertMsg (
          nixosAlwaysOnSlice.IOWeight == 100
        ) "dedicated always-on IOWeight must default to 100";
        assert lib.assertMsg (nixosAlwaysOnSlice.MemoryHigh == "8G") "MemoryHigh must be 8G";
        assert lib.assertMsg (nixosAlwaysOnSlice.MemoryMax == "12G") "MemoryMax must be 12G";
        assert lib.assertMsg (nixosAlwaysOnSlice.MemorySwapMax == "0") "MemorySwapMax must be 0";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.IOSchedulingClass == "best-effort"
        ) "dedicated always-on IOSchedulingClass must default to best-effort";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.CPUSchedulingPolicy == "other"
        ) "dedicated always-on CPUSchedulingPolicy must default to other";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.Nice == 0
        ) "dedicated always-on Nice must default to 0";
        assert lib.assertMsg (
          gateHarnessEval.config.systemd.slices.garimpo-worker.sliceConfig.CPUWeight == 10
        ) "gated workstation CPUWeight must default to 10";
        assert lib.assertMsg (
          gateSvc.IOSchedulingClass == "best-effort"
        ) "gated workstation IOSchedulingClass must default to best-effort";
        assert lib.assertMsg (
          gateSvc.CPUSchedulingPolicy == "other"
        ) "gated workstation CPUSchedulingPolicy must default to other";
        assert lib.assertMsg (gateSvc.Nice == 10) "gated workstation Nice must default to 10";
        assert lib.assertMsg (
          gateHarnessEval.config.services.garimpo-worker.availabilityGate.intervalSeconds == 15
        ) "nvidia gate intervalSeconds must default to 15";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.OOMScoreAdjust == 500
        ) "OOMScoreAdjust must be 500";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.NoNewPrivileges == true
        ) "NoNewPrivileges must be true without rootlessPodman";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.ProtectHome == true
        ) "ProtectHome must be true";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.ProtectSystem == "strict"
        ) "ProtectSystem must be strict";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.PrivateDevices == true
        ) "PrivateDevices must be true without nvidia gate";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.DevicePolicy == "closed"
        ) "DevicePolicy must be closed";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.ProtectControlGroups == true
        ) "ProtectControlGroups must be true without rootlessPodman";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.LoadCredential == [
            "token:/run/secrets/garimpo-worker-token"
          ]
        ) "LoadCredential must wire only the worker token";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.wantedBy == [ "multi-user.target" ]
        ) "always-on worker must be wantedBy multi-user.target";
        assert lib.assertMsg (
          !(nixosAlwaysOnCfg.systemd.timers ? garimpo-worker)
        ) "always-on worker must not define a timer";
        assert lib.assertMsg (nixosDesktopSlice.CPUQuota == "1600%") "desktop CPUQuota is 1600%";
        assert lib.assertMsg (nixosDesktopSlice.MemoryHigh == "24G") "desktop MemoryHigh is 24G";
        assert lib.assertMsg (nixosDesktopSlice.MemoryMax == "32G") "desktop MemoryMax is 32G";
        assert lib.assertMsg (
          nixosDesktopSvc.serviceConfig.NoNewPrivileges == false
        ) "rootlessPodman must relax outer NoNewPrivileges for newuidmap";
        assert lib.assertMsg (
          nixosDesktopSvc.serviceConfig.Delegate == true
        ) "rootlessPodman must enable Delegate";
        assert lib.assertMsg (
          nixosDesktopSvc.serviceConfig.PrivateDevices == false
        ) "nvidia gate must disable PrivateDevices while keeping DevicePolicy=closed";
        assert lib.assertMsg (
          nixosDesktopSvc.serviceConfig.DeviceAllow == [
            "/dev/nvidiactl rw"
            "/dev/nvidia0 rw"
          ]
        ) "nvidia gate must allow only configured GPU devices";
        assert lib.assertMsg (
          builtins.head nixosDesktopSvc.path == "/run/wrappers"
        ) "rootlessPodman must put /run/wrappers first on PATH";
        assert lib.assertMsg (
          nixosDesktopSvc.wantedBy == [ ]
        ) "scheduled desktop worker must not start at boot";
        assert lib.assertMsg (
          nixosDesktopSvc.restartIfChanged == false
        ) "scheduled desktop worker must set restartIfChanged = false";
        assert lib.assertMsg (
          nixosDesktopSvc.serviceConfig ? ExecCondition
          && nixosDesktopCfg.services.garimpo-worker.availabilityGate.leaseMaxRootDiskPercent == 70
        ) "scheduled availability gate must set ExecCondition and lease disk headroom";
        assert lib.assertMsg
          (builtins.elem "AF_NETLINK" nixosDesktopSvc.serviceConfig.RestrictAddressFamilies)
          "rootlessPodman must allow AF_NETLINK";
        assert lib.assertMsg (
          nixosDesktopCfg.systemd.timers.garimpo-worker.timerConfig.Persistent == false
        ) "off-hours start timer must set Persistent = false";
        assert lib.assertMsg (
          nixosDesktopCfg.systemd.timers.garimpo-worker-stop.timerConfig.Persistent == false
        ) "off-hours stop timer must set Persistent = false";
        assert lib.assertMsg (
          nixosDesktopCfg.systemd.timers.garimpo-worker-stop.timerConfig.AccuracySec == "1s"
        ) "off-hours stop timer must bound AccuracySec to 1s";
        assert lib.assertMsg (
          gateHarnessEval.config.systemd.timers ? garimpo-worker
          && gateHarnessEval.config.systemd.timers.garimpo-worker.timerConfig.Persistent == false
        ) "gated always-on worker must define a non-persistent retry timer";
        assert lib.assertMsg (
          let
            common = import ./common.nix { inherit lib; };
            svc = nixosPathGateEval.config.systemd.services.garimpo-worker;
            start = svc.serviceConfig.ExecStart;
          in
          !(svc.serviceConfig ? ExecCondition)
          && common.isUnderDir builtins.storeDir start
          && builtins.getContext start != { }
        ) "unscheduled path gate must omit ExecCondition and keep launcher store context";
        assert lib.assertMsg (
          nixosAssertionBaselineEval.config.services.garimpo-worker.enable == true
        ) "nixos assertion baseline must pass";
        assert lib.assertMsg (
          nixosDedicatedCfg.services.garimpo-worker.maxConcurrency == 2
          && nixosDedicatedCfg.services.garimpo-worker.availabilityGate.enable == false
          && nixosDedicatedCfg.services.garimpo-worker.schedule.enable == false
          && nixosDedicatedSlice.CPUWeight == 100
          && nixosDedicatedSlice.IOWeight == 100
          && nixosDedicatedSvc.serviceConfig.IOSchedulingClass == "best-effort"
          && nixosDedicatedSvc.serviceConfig.CPUSchedulingPolicy == "other"
          && nixosDedicatedSvc.serviceConfig.Nice == 0
          && nixosDedicatedSvc.wantedBy == [ "multi-user.target" ]
          && !(nixosDedicatedSvc.serviceConfig ? ExecCondition)
          && !(nixosDedicatedCfg.systemd.timers ? garimpo-worker)
        ) "nixos dedicated preset must default to always-on, concurrency 2, and full priority";
        assert lib.assertMsg (
          nixosDedicatedOverrideCfg.services.garimpo-worker.maxConcurrency == 4
          && nixosDedicatedOverrideCfg.services.garimpo-worker.availabilityGate.enable == true
          && !(nixosDedicatedOverrideSvc.serviceConfig ? ExecCondition)
          && nixosDedicatedOverrideSlice.CPUWeight == 50
          && nixosDedicatedOverrideSlice.IOWeight == 100
          && nixosDedicatedOverrideSvc.serviceConfig.Nice == 0
        ) "nixos dedicated preset values must remain overridable";
        assert lib.assertMsg (
          let
            worker = nixosWorkstationCfg.services.garimpo-worker;
            gate = worker.availabilityGate;
            gc = worker.nixGc;
            nix = nixosWorkstationCfg.nix.settings;
          in
          worker.maxConcurrency == 1
          && gate.enable == true
          && gate.maxRootDiskPercent == 85
          && gate.leaseMaxRootDiskPercent == 80
          && gc.triggerDiskPercent == 75
          && gc.targetDiskPercent == 70
          && nix.min-free == 16 * 1024 * 1024 * 1024
          && nix.max-free == 48 * 1024 * 1024 * 1024
          && worker.schedule.enable == false
          && nixosWorkstationSlice.CPUWeight == 10
          && nixosWorkstationSlice.IOWeight == 10
          && nixosWorkstationSvc.serviceConfig.IOSchedulingClass == "best-effort"
          && nixosWorkstationSvc.serviceConfig.CPUSchedulingPolicy == "other"
          && nixosWorkstationSvc.serviceConfig.Nice == 10
          && !(nixosWorkstationSvc.serviceConfig ? ExecCondition)
          && nixosWorkstationCfg.systemd.timers ? garimpo-worker
          && nixosWorkstationCfg.systemd.timers.garimpo-worker.timerConfig.Persistent == false
        ) "nixos workstation preset must default to low priority behind gate and disk ceiling";
        assert lib.assertMsg (
          let
            gate = nixosWorkstationOverrideCfg.services.garimpo-worker.availabilityGate;
          in
          gate.maxRootDiskPercent == 75
          && gate.leaseMaxRootDiskPercent == 70
          && nixosWorkstationOverrideSvc.serviceConfig.Nice == 5
          && nixosWorkstationOverrideSlice.CPUWeight == 10
        ) "nixos workstation preset values must remain overridable";
        assert lib.assertMsg (lib.all lib.id nixosNegativeChecks) "negative NixOS checks must fail";
        true;

      mockNvidiaSmi = pkgs.writeShellScript "mock-nvidia-smi" ''
        case "$1" in
          --query-gpu=utilization.gpu) cat "$GARIMPO_TEST_DIR/gpu.util" ;;
          --query-compute-apps=pid) cat "$GARIMPO_TEST_DIR/gpu.compute" ;;
          pmon) cat "$GARIMPO_TEST_DIR/gpu.pmon" ;;
          *) exit 1 ;;
        esac
      '';

      mockNixosCustom = pkgs.writeShellScript "mock-nixos-custom" ''
        exit "$(cat "$GARIMPO_TEST_DIR/custom.rc")"
      '';

      mockInhibitFile = pkgs.writeText "garimpo-test-inhibit" "";

      gateHarnessConfig = inhibitFile: {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          availabilityGate = {
            enable = true;
            inherit inhibitFile;
            checkSystemdInhibit = false;
            command = mockNixosCustom;
            nvidia = {
              enable = true;
              nvidiaSmiPath = toString mockNvidiaSmi;
              maxUtilizationPercent = 15;
              ignoredClients = [
                "Hyprland"
                "Xorg"
                "foo.bar"
              ];
            };
          };
        };
      };

      gateHarnessEval = assertAllPassed "nixos-gate-behavior" (
        evalNixosAssertion (gateHarnessConfig "/nonexistent/garimpo-test-inhibit")
      );

      inhibitedGateEval = assertAllPassed "nixos-gate-inhibited" (
        evalNixosAssertion (gateHarnessConfig (toString mockInhibitFile))
      );

      invalidTzGateEval = assertAllPassed "nixos-gate-invalid-tz" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          availabilityGate = {
            enable = true;
            inhibitFile = null;
            checkSystemdInhibit = false;
            timeWindow = {
              enable = true;
              timezone = "America/Sao_Paul";
              start = "00:00";
              end = "23:59";
            };
          };
        };
      });

      missingNvidiaGateEval = assertAllPassed "nixos-gate-missing-nvidia" (evalNixosAssertion {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          availabilityGate = {
            enable = true;
            inhibitFile = null;
            checkSystemdInhibit = false;
            nvidia = {
              enable = true;
              nvidiaSmiPath = "/nonexistent/nvidia-smi";
            };
          };
        };
      });

      gateLauncher = e: e.config.systemd.services.garimpo-worker.serviceConfig.ExecStart;
      nixosGateLauncher = gateLauncher gateHarnessEval;
      inhibitedGateLauncher = gateLauncher inhibitedGateEval;
      invalidTzGateLauncher = gateLauncher invalidTzGateEval;
      missingNvidiaGateLauncher = gateLauncher missingNvidiaGateEval;
      desktopGate = nixosDesktopSvc.serviceConfig.ExecCondition;

      bootProbe = pkgs.writeText "garimpo-boot-probe.nix" ''
        derivation {
          name = "garimpo-boot-probe";
          system = builtins.currentSystem;
          builder = "/bin/sh";
          args = [ "-c" "echo built > $out" ];
        }
      '';
    in
    {
      nixosModule =
        assert nixosStaticAssertions;
        pkgs.runCommand "garimpo-nixos-module-check"
          {
            nativeBuildInputs = [ pkgs.gnugrep ];
          }
          ''
            grep -qFx -- 'narinfo-cache-negative-ttl = 0' \
              ${nixosAlwaysOnCfg.environment.etc."nix/nix.conf".source}
            grep -qFx -- 'fallback = true' \
              ${nixosAlwaysOnCfg.environment.etc."nix/nix.conf".source}
            grep -qFx -- 'narinfo-cache-negative-ttl = 60' \
              ${nixosCacheOverrideCfg.environment.etc."nix/nix.conf".source}
            grep -qFx -- 'fallback = false' \
              ${nixosCacheOverrideCfg.environment.etc."nix/nix.conf".source}

            argv="$(${nixosBudgetedSvc.serviceConfig.ExecStart} | head -n 1)"
            for wanted in \
              "[--budget-cores-millicores] [24000] [--budget-memory-mib] [40960]" \
              "[--budget-max-jobs] [4]" \
              "[--present-budget-cores-millicores] [8000] [--present-budget-memory-mib] [12288]" \
              "[--pressure] [disk-used-percent=70:90]" \
              "[--pause-file] [/run/garimpo-worker/pause]" \
              "[--owner-active-cmd] [/nix/store/"; do
              if ! grep -qF -- "$wanted" <<<"$argv"; then
                echo "expected $wanted in: $argv" >&2
                exit 1
              fi
            done

            if ${nixosAlwaysOnSvc.serviceConfig.ExecStart} >/dev/null 2>&1; then
              echo "expected launcher to fail without CREDENTIALS_DIRECTORY" >&2
              exit 1
            fi

            creds="$TMPDIR/creds"
            mkdir -p "$creds"
            : > "$creds/token"
            if CREDENTIALS_DIRECTORY="$creds" \
              ${nixosAlwaysOnSvc.serviceConfig.ExecStart} >/dev/null 2>&1; then
              echo "expected launcher to fail on empty token credential" >&2
              exit 1
            fi

            echo "expect: launcher passes the configured args and env with systemd credentials"
            printf 'secret-worker-token' > "$creds/token"
            result="$(CREDENTIALS_DIRECTORY="$creds" ${nixosAlwaysOnSvc.serviceConfig.ExecStart})"
            grep -qF -- '--server] [https://garimpo.tail174781.ts.net]' <<<"$result"
            grep -qF -- "--token-file] [$creds/token]" <<<"$result"
            grep -qF -- '--nix-gc-trigger-disk-percent] [75]' <<<"$result"
            grep -qF -- '--nix-gc-target-disk-percent] [70]' <<<"$result"
            grep -qF -- 'GARIMPO_WORKER_LABELS=nix,x86_64-linux' <<<"$result"
            grep -qF -- "GARIMPO_WORKER_TOKEN_FILE=$creds/token" <<<"$result"

            dedicated_result="$(
              CREDENTIALS_DIRECTORY="$creds" ${nixosDedicatedSvc.serviceConfig.ExecStart}
            )"
            grep -qF -- '--max-concurrency] [2]' <<<"$dedicated_result"
            if grep -qF -- '--gate-cmd]' <<<"$dedicated_result"; then
              echo "expected nixos dedicated preset launcher to omit --gate-cmd" >&2
              exit 1
            fi

            workstation_result="$(
              CREDENTIALS_DIRECTORY="$creds" ${nixosWorkstationSvc.serviceConfig.ExecStart}
            )"
            grep -qF -- '--max-concurrency] [1]' <<<"$workstation_result"
            grep -qF -- '--gate-cmd]' <<<"$workstation_result"
            workstation_gate="$(
              awk -F= '/^GARIMPO_WORKER_GATE_CMD=/{print $2; exit}' <<<"$workstation_result"
            )"
            grep -qF -- 'GARIMPO_GATE_MODE' "$workstation_gate"
            grep -qF -- '80%' "$workstation_gate"
            grep -qF -- '(stop limit 85%)' "$workstation_gate"

            extract_gate() {
              awk -F= '/^GARIMPO_WORKER_GATE_CMD=/{print $2; exit}' <<<"$("$1")"
            }
            nixosGate="$(extract_gate ${nixosGateLauncher})"
            inhibitedGate="$(extract_gate ${inhibitedGateLauncher})"
            invalidTzGate="$(extract_gate ${invalidTzGateLauncher})"
            missingNvidiaGate="$(extract_gate ${missingNvidiaGateLauncher})"

            if "$missingNvidiaGate" 2>/dev/null; then
              echo "expected gate to fail closed when nvidia-smi is missing" >&2
              exit 1
            fi
            if "$invalidTzGate" 2>/dev/null; then
              echo "expected gate to fail closed on invalid IANA timezone" >&2
              exit 1
            fi
            grep -qF -- 'systemctl show --property=ActiveState --value' ${desktopGate}
            grep -qF -- '70%' ${desktopGate}
            grep -qF -- '(stop limit 75%)' ${desktopGate}

            test_dir="$TMPDIR/nixos-gate"
            mkdir -p "$test_dir"

            printf '4\n' > "$test_dir/gpu.util"
            : > "$test_dir/gpu.compute"
            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            printf '0 1234 G 1 2 - - - - Hyprland\n' >> "$test_dir/gpu.pmon"
            printf '0 1235 G 1 2 - - - - foo.bar\n' >> "$test_dir/gpu.pmon"
            printf '0\n' > "$test_dir/custom.rc"

            GARIMPO_TEST_DIR="$test_dir" "$nixosGate"

            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            printf '0 1236 G 1 2 - - - - fooXbar\n' >> "$test_dir/gpu.pmon"
            if GARIMPO_TEST_DIR="$test_dir" "$nixosGate" 2>/dev/null; then
              echo "expected fooXbar not to match literal ignoredClient foo.bar" >&2
              exit 1
            fi

            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            printf '0 1237 G 1 2 - - - - Game Xorg\n' >> "$test_dir/gpu.pmon"
            if GARIMPO_TEST_DIR="$test_dir" "$nixosGate" 2>/dev/null; then
              echo "expected spaced process name 'Game Xorg' to veto" >&2
              exit 1
            fi

            : > "$test_dir/gpu.pmon"
            if GARIMPO_TEST_DIR="$test_dir" "$nixosGate" 2>/dev/null; then
              echo "expected empty nvidia-smi pmon output to fail closed" >&2
              exit 1
            fi
            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            printf '0 1234 G 1 2 - - - - Hyprland\n' >> "$test_dir/gpu.pmon"

            GARIMPO_TEST_DIR="$test_dir" "$nixosGate"
            if err="$(
              GARIMPO_TEST_DIR="$test_dir" GARIMPO_GATE_STRUCTURED=1 "$inhibitedGate" 2>&1
            )"; then
              echo "expected gate to veto when inhibit file exists" >&2
              exit 1
            fi
            grep -qF -- "$(printf 'inhibit\tinhibit file present:')" <<<"$err"

            printf '42\n' > "$test_dir/gpu.util"
            if err="$(
              GARIMPO_TEST_DIR="$test_dir" GARIMPO_GATE_STRUCTURED=1 "$nixosGate" 2>&1
            )"; then
              echo "expected gate to veto when GPU utilization > 15%" >&2
              exit 1
            fi
            if [ "$err" != "$(printf 'gpu\tNVIDIA GPU busy (42%%, limit 15%%)')" ]; then
              echo "expected structured gpu veto, got: $err" >&2
              exit 1
            fi

            printf '2\n' > "$test_dir/gpu.util"
            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            printf '0 9999 G 2 10 - - - - wine64-preloader\n' >> "$test_dir/gpu.pmon"
            if GARIMPO_TEST_DIR="$test_dir" "$nixosGate" 2>/dev/null; then
              echo "expected a paused game (non-compositor 3D client) to veto at 2% GPU" >&2
              exit 1
            fi

            printf 'NVML version mismatch\n' > "$test_dir/gpu.util"
            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            if GARIMPO_TEST_DIR="$test_dir" "$nixosGate" 2>/dev/null; then
              echo "expected gate to fail closed on unparseable nvidia-smi output" >&2
              exit 1
            fi

            printf '0\n' > "$test_dir/gpu.util"
            printf '1\n' > "$test_dir/custom.rc"
            if GARIMPO_TEST_DIR="$test_dir" "$nixosGate" 2>/dev/null; then
              echo "expected custom gate hook veto to fail gate" >&2
              exit 1
            fi

            touch "$out"
          '';

      nixosModuleBoot = pkgs.testers.runNixOSTest {
        name = "garimpo-nixos-module-boot";
        requiredFeatures.kvm = false;

        nodes.machine = {
          imports = [ self.nixosModules.garimpo-worker ];
          virtualisation = {
            writableStore = true;
            additionalPaths = [ bootProbe ];
          };
          nix = {
            settings = {
              experimental-features = hostFeatures;
              substituters = lib.mkForce [ ];
            };
            extraOptions = "experimental-features = nix-command flakes";
          };
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            nixGc.enable = false;
          };
        };

        testScript = ''
          machine.wait_for_unit("multi-user.target")
          build = "NIX_REMOTE=daemon nix-build --no-out-link ${bootProbe}"
          output = machine.succeed(f"su -s /bin/sh garimpo-worker -c '{build}'").strip()
          assert machine.succeed(f"cat {output}").strip() == "built"
          machine.succeed("systemctl is-active nix-daemon.service")
          machine.succeed("grep -r nix-build-uid- /nix/var/nix/cgroups")
        '';
      };
    }
    // import ./workstation-check.nix {
      inherit self pkgs runnerEntrypoint;
      logindOwnerActive = lib.getExe nixosBudgetedCfg.services.garimpo-worker.ownerActiveCommand;
    }
    // import ./quickstart-check.nix {
      inherit
        self
        pkgs
        assertAllPassed
        evalDarwin
        evalNixos
        ;
    };
in
{
  darwinModule = darwinModuleCheck;
}
// lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux nixosChecks
