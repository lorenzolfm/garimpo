{
  self,
  nixpkgs,
  pkgs,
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
    assert lib.assertMsg (failures == [ ]) (
      "${label}: unexpected assertion failures: ${lib.concatStringsSep "; " failures}"
    );
    eval;

  assertSomeFailed =
    label: eval:
    let
      failures = failedAssertions eval;
    in
    assert lib.assertMsg (failures != [ ]) "${label}: expected an assertion failure, got none";
    true;

  # Lightweight nix-darwin stub so darwinModules.garimpo-worker is evaluated and
  # plist-validated on every system, including x86_64-linux CI.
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
        nix.package = lib.mkOption {
          type = lib.types.package;
          default = pkgs.nix;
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
    };
  });

  darwinNegativeChecks = [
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
    (assertSomeFailed "darwin-tilde-statedir" (evalDarwin {
      services.garimpo-worker = {
        enable = true;
        package = fakeWorker;
        serverUrl = "https://garimpo.tail174781.ts.net";
        stateDir = "~/garimpo-worker";
      };
    }))
  ];

  darwinAgentCfg = darwinAgentEval.config;
  darwinAgentSvc = darwinAgentCfg.launchd.user.agents.garimpo-worker.serviceConfig;
  darwinDaemonCfg = darwinDaemonEval.config;
  darwinDaemonSvc = darwinDaemonCfg.launchd.daemons.garimpo-worker.serviceConfig;

  darwinDefaultPkgName = darwinDefaultPkgEval.config.services.garimpo-worker.package.pname;

  darwinStaticAssertions =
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
    assert lib.assertMsg (darwinDaemonSvc.KeepAlive == true) "daemon must set KeepAlive = true";
    assert lib.assertMsg (
      !(darwinDaemonSvc ? StartInterval)
    ) "ungated daemon must not set StartInterval";
    assert lib.assertMsg (lib.all lib.id darwinNegativeChecks) "negative Darwin checks must fail";
    true;

  agentPlist = pkgs.writeText "org.garimpo.worker.agent.plist" (
    lib.generators.toPlist { escape = true; } darwinAgentSvc
  );
  daemonPlist = pkgs.writeText "org.garimpo.worker.daemon.plist" (
    lib.generators.toPlist { escape = true; } darwinDaemonSvc
  );

  mockPmset = pkgs.writeShellScript "mock-pmset" ''
    if [ -e "$GARIMPO_TEST_DIR/pmset.fail" ]; then
      exit 1
    fi
    cat "$GARIMPO_TEST_DIR/pmset.out"
  '';

  mockIoreg = pkgs.writeShellScript "mock-ioreg" ''
    if [ -e "$GARIMPO_TEST_DIR/ioreg.fail" ]; then
      exit 1
    fi
    cat "$GARIMPO_TEST_DIR/ioreg.out"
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

  darwinGateLauncher = builtins.head (
    darwinGateHarnessEval.config.launchd.user.agents.garimpo-worker.serviceConfig.ProgramArguments
  );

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
        # 1. Validate generated launchd plists are well-formed XML with required keys.
        xmllint --noout ${agentPlist}
        xmllint --noout ${daemonPlist}
        grep -qF '<string>org.garimpo.worker</string>' ${agentPlist}
        grep -qF '<string>Background</string>' ${agentPlist}
        grep -qF '<key>StartInterval</key>' ${agentPlist}
        grep -qF '<key>UserName</key>' ${daemonPlist}
        grep -qF '<string>_garimpo-worker</string>' ${daemonPlist}

        # 2. Verify Darwin launcher & availability gate behavior.
        test_dir="$TMPDIR/darwin-gate"
        fake_home="$TMPDIR/home"
        mkdir -p "$test_dir" "$fake_home"
        printf '0\n' > "$test_dir/custom.rc"

        # Battery power: launcher exits 0 cleanly without starting worker.
        printf "Now drawing from 'Battery Power'\n" > "$test_dir/pmset.out"
        printf '    "HIDIdleTime" = 900000000000\n' > "$test_dir/ioreg.out"
        result="$(GARIMPO_TEST_DIR="$test_dir" HOME="$fake_home" ${darwinGateLauncher})"
        if [ -n "$result" ]; then
          echo "expected battery veto to skip worker launch, got: $result" >&2
          exit 1
        fi

        # AC power but active user (120s idle < 600s): skips worker cleanly.
        printf "Now drawing from 'AC Power'\n" > "$test_dir/pmset.out"
        printf '    "HIDIdleTime" = 120000000000\n' > "$test_dir/ioreg.out"
        result="$(GARIMPO_TEST_DIR="$test_dir" HOME="$fake_home" ${darwinGateLauncher})"
        if [ -n "$result" ]; then
          echo "expected active-user veto to skip worker launch, got: $result" >&2
          exit 1
        fi

        # pmset failure fails closed.
        printf '    "HIDIdleTime" = 900000000000\n' > "$test_dir/ioreg.out"
        touch "$test_dir/pmset.fail"
        result="$(GARIMPO_TEST_DIR="$test_dir" HOME="$fake_home" ${darwinGateLauncher})"
        if [ -n "$result" ]; then
          echo "expected pmset failure to fail closed, got: $result" >&2
          exit 1
        fi
        rm -f "$test_dir/pmset.fail"

        # Custom hook veto propagates.
        printf '1\n' > "$test_dir/custom.rc"
        result="$(GARIMPO_TEST_DIR="$test_dir" HOME="$fake_home" ${darwinGateLauncher})"
        if [ -n "$result" ]; then
          echo "expected custom gate hook veto to skip worker launch, got: $result" >&2
          exit 1
        fi
        printf '0\n' > "$test_dir/custom.rc"

        # AC power + idle >= 600s + clear: launches worker and creates state dir.
        result="$(GARIMPO_TEST_DIR="$test_dir" HOME="$fake_home" ${darwinGateLauncher})"
        grep -qF -- '--server] [https://garimpo.tail174781.ts.net]' <<<"$result"
        grep -qF -- '--gate-cmd]' <<<"$result"
        grep -qF -- 'GARIMPO_WORKER_NIX_CORES=4' <<<"$result"
        grep -qF -- 'GARIMPO_WORKER_NIX_MAX_JOBS=1' <<<"$result"
        test -d "$fake_home/Library/Application Support/garimpo-worker"

        touch "$out"
      '';

  # Linux-only NixOS module evaluation and behavioral checks.
  nixosChecks =
    let
      evalNixos =
        module:
        nixpkgs.lib.nixosSystem {
          inherit (pkgs.stdenv.hostPlatform) system;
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
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          labels = [
            "nix"
            "x86_64-linux"
          ];
          tokenFile = "/run/secrets/garimpo-worker-token";
          maxConcurrency = 2;
          attic = {
            endpoint = "https://attic.tail174781.ts.net";
            cache = "main";
            tokenFile = "/run/secrets/attic-push-token";
          };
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

      nixosNegativeChecks = [
        (assertSomeFailed "nixos-store-token" (evalNixos {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            tokenFile = "${builtins.storeDir}/leaked-secret";
          };
        }))
        (assertSomeFailed "nixos-bad-url" (evalNixos {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "ftp://garimpo.invalid";
          };
        }))
        (assertSomeFailed "nixos-root-user" (evalNixos {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            user = "root";
          };
        }))
        (assertSomeFailed "nixos-low-subuid" (evalNixos {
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
        (assertSomeFailed "nixos-bad-cpu-quota" (evalNixos {
          services.garimpo-worker = {
            enable = true;
            package = fakeWorker;
            serverUrl = "https://garimpo.tail174781.ts.net";
            resources.cpuQuota = "16cores";
          };
        }))
        (assertSomeFailed "nixos-empty-window" (evalNixos {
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
      ];

      nixosAlwaysOnCfg = nixosAlwaysOnEval.config;
      nixosAlwaysOnSvc = nixosAlwaysOnCfg.systemd.services.garimpo-worker;
      nixosAlwaysOnSlice = nixosAlwaysOnCfg.systemd.slices.garimpo-worker.sliceConfig;

      nixosDesktopCfg = nixosDesktopEval.config;
      nixosDesktopSvc = nixosDesktopCfg.systemd.services.garimpo-worker;
      nixosDesktopSlice = nixosDesktopCfg.systemd.slices.garimpo-worker.sliceConfig;

      nixosDefaultPkgName = nixosDefaultPkgEval.config.services.garimpo-worker.package.pname;

      nixosStaticAssertions =
        assert lib.assertMsg (
          nixosDefaultPkgName == "garimpo-worker"
        ) "default package must be garimpo-worker";
        assert lib.assertMsg (nixosAlwaysOnCfg.users.users.garimpo-worker.isSystemUser
        ) "worker user must be a system user";
        assert lib.assertMsg (nixosAlwaysOnSlice.CPUWeight == 10) "CPUWeight must default to 10";
        assert lib.assertMsg (nixosAlwaysOnSlice.MemoryHigh == "8G") "MemoryHigh must be 8G";
        assert lib.assertMsg (nixosAlwaysOnSlice.MemoryMax == "12G") "MemoryMax must be 12G";
        assert lib.assertMsg (nixosAlwaysOnSlice.MemorySwapMax == "0") "MemorySwapMax must be 0";
        assert lib.assertMsg (
          nixosAlwaysOnSvc.serviceConfig.IOSchedulingClass == "idle"
        ) "IOSchedulingClass must be idle";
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
            "attic-token:/run/secrets/attic-push-token"
          ]
        ) "LoadCredential must wire both token and attic-token";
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
        ) "enabled availability gate must set ExecCondition";
        assert lib.assertMsg (
          nixosDesktopCfg.systemd.timers.garimpo-worker.timerConfig.Persistent == false
        ) "off-hours start timer must set Persistent = false";
        assert lib.assertMsg (
          nixosDesktopCfg.systemd.timers.garimpo-worker-stop.timerConfig.Persistent == false
        ) "off-hours stop timer must set Persistent = false";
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

      gateHarnessEval = assertAllPassed "nixos-gate-behavior" (evalNixos {
        services.garimpo-worker = {
          enable = true;
          package = fakeWorker;
          serverUrl = "https://garimpo.tail174781.ts.net";
          availabilityGate = {
            enable = true;
            inhibitFile = "/tmp/garimpo-test-inhibit";
            checkSystemdInhibit = false;
            command = mockNixosCustom;
            nvidia = {
              enable = true;
              nvidiaSmiPath = toString mockNvidiaSmi;
              maxUtilizationPercent = 15;
            };
          };
        };
      });

      missingNvidiaGateEval = assertAllPassed "nixos-gate-missing-nvidia" (evalNixos {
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

      gateCond =
        e:
        let
          svc = e.config.systemd.services.garimpo-worker;
        in
        svc.serviceConfig.ExecCondition;
      nixosGate = gateCond gateHarnessEval;
      missingNvidiaGate = gateCond missingNvidiaGateEval;
    in
    {
      nixosModule =
        assert nixosStaticAssertions;
        pkgs.runCommand "garimpo-nixos-module-check"
          {
            nativeBuildInputs = [ pkgs.gnugrep ];
          }
          ''
            # 1. Launcher fails closed without CREDENTIALS_DIRECTORY.
            if ${nixosAlwaysOnSvc.serviceConfig.ExecStart} >/dev/null 2>&1; then
              echo "expected launcher to fail without CREDENTIALS_DIRECTORY" >&2
              exit 1
            fi

            # 2. Launcher passes expected args & env with systemd credentials.
            creds="$TMPDIR/creds"
            mkdir -p "$creds"
            printf 'secret-worker-token' > "$creds/token"
            printf 'secret-attic-token' > "$creds/attic-token"
            result="$(CREDENTIALS_DIRECTORY="$creds" ${nixosAlwaysOnSvc.serviceConfig.ExecStart})"
            grep -qF -- '--server] [https://garimpo.tail174781.ts.net]' <<<"$result"
            grep -qF -- "--token-file] [$creds/token]" <<<"$result"
            grep -qF -- '--attic-endpoint] [https://attic.tail174781.ts.net]' <<<"$result"
            grep -qF -- '--attic-cache] [main]' <<<"$result"
            grep -qF -- "--attic-token-file] [$creds/attic-token]" <<<"$result"
            grep -qF -- 'GARIMPO_WORKER_LABELS=nix,x86_64-linux' <<<"$result"
            grep -qF -- "GARIMPO_WORKER_TOKEN_FILE=$creds/token" <<<"$result"

            # 3. Missing nvidia-smi fails closed.
            if ${missingNvidiaGate}; then
              echo "expected gate to fail closed when nvidia-smi is missing" >&2
              exit 1
            fi

            # 4. Gate behavioral checks: idle GPU, inhibit, util, 3D client, parse error, hook.
            test_dir="$TMPDIR/nixos-gate"
            inhibit="/tmp/garimpo-test-inhibit"
            mkdir -p "$test_dir"
            trap 'rm -f "$inhibit"' EXIT

            printf '4\n' > "$test_dir/gpu.util"
            : > "$test_dir/gpu.compute"
            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            printf '0 1234 G 1 2 - - - - Hyprland\n' >> "$test_dir/gpu.pmon"
            printf '0\n' > "$test_dir/custom.rc"

            GARIMPO_TEST_DIR="$test_dir" ${nixosGate}

            # Manual inhibit vetoes.
            touch "$inhibit"
            if GARIMPO_TEST_DIR="$test_dir" ${nixosGate}; then
              echo "expected gate to veto when inhibit file exists" >&2
              exit 1
            fi
            rm -f "$inhibit"

            # High GPU utilization vetoes.
            printf '42\n' > "$test_dir/gpu.util"
            if GARIMPO_TEST_DIR="$test_dir" ${nixosGate}; then
              echo "expected gate to veto when GPU utilization > 15%" >&2
              exit 1
            fi

            # Non-compositor graphics client (game on pause screen) vetoes even at 2% util.
            printf '2\n' > "$test_dir/gpu.util"
            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            printf '0 9999 G 2 10 - - - - wine64-preloader\n' >> "$test_dir/gpu.pmon"
            if GARIMPO_TEST_DIR="$test_dir" ${nixosGate}; then
              echo "expected gate to veto on non-compositor 3D client" >&2
              exit 1
            fi

            # Non-numeric GPU output fails closed.
            printf 'NVML version mismatch\n' > "$test_dir/gpu.util"
            printf '# gpu pid type sm mem enc dec jpg ofa command\n' > "$test_dir/gpu.pmon"
            if GARIMPO_TEST_DIR="$test_dir" ${nixosGate}; then
              echo "expected gate to fail closed on unparseable nvidia-smi output" >&2
              exit 1
            fi

            # Custom hook veto propagates.
            printf '0\n' > "$test_dir/gpu.util"
            printf '1\n' > "$test_dir/custom.rc"
            if GARIMPO_TEST_DIR="$test_dir" ${nixosGate}; then
              echo "expected custom gate hook veto to fail gate" >&2
              exit 1
            fi

            touch "$out"
          '';
    };
in
{
  darwinModule = darwinModuleCheck;
}
// lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux nixosChecks
