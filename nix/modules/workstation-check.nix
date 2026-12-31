{
  self,
  pkgs,
  logindOwnerActive,
  runnerEntrypoint,
}:
let
  inherit (pkgs.stdenv.hostPlatform) system;
  cores = 3;

  python = pkgs.python3.withPackages (packages: [
    packages.grpcio
    packages.protobuf
  ]);

  protobufs =
    pkgs.runCommand "garimpo-fake-control-plane-protobufs"
      {
        nativeBuildInputs = [ (pkgs.python3.withPackages (packages: [ packages.grpcio-tools ])) ];
      }
      ''
        mkdir -p "$out"
        cd ${../../proto}
        python3 -m grpc_tools.protoc -I . --python_out="$out" garimpo/v1/*.proto
      '';

  ownerActive = pkgs.writeShellApplication {
    name = "test-owner-active";
    text = "[ -e /run/owner-is-here ]";
  };

  jobs = pkgs.writeText "garimpo-workstation-jobs.nix" ''
    { name, script }:
    derivation {
      inherit name;
      system = "${system}";
      builder = "/bin/sh";
      args = [ "-c" script ];
    }
  '';

  spin = pkgs.writeText "garimpo-workstation-spin.py" ''
    import json, multiprocessing, time

    SECONDS = 4

    fork = multiprocessing.get_context("fork")
    loops = fork.RawArray("Q", ${toString cores})

    def spin(core):
        while True:
            for _ in range(1000):
                pass
            loops[core] += 1000

    def cpu(group):
        with open(f"/sys/fs/cgroup/{group}/cpu.stat") as stat:
            return int(stat.readline().split()[1]) / 1e6

    def sample():
        return {
            "seconds": time.monotonic(),
            "loops": sum(loops),
            "owner_cpu": cpu("user.slice"),
            "ci_cpu": cpu("garimpo.slice"),
        }

    for core in range(${toString cores}):
        fork.Process(target=spin, args=(core,), daemon=True).start()
    while not all(loops):
        time.sleep(0.01)
    before = sample()
    time.sleep(SECONDS)
    after = sample()
    print(json.dumps({key: after[key] - before[key] for key in before}))
  '';

  fillMemory = pkgs.writeText "garimpo-workstation-fill-memory.py" ''
    import time

    def available_mib():
        with open("/proc/meminfo") as meminfo:
            lines = dict(line.split(":") for line in meminfo)
        return int(lines["MemAvailable"].split()[0]) // 1024

    held = []
    while available_mib() > 450:
        held.append(bytearray(b"x") * (16 * 1024 * 1024))
    time.sleep(600)
  '';

  freezePodmanClient = pkgs.writeShellScript "garimpo-workstation-freeze-podman-client" ''
    set -u
    unit=/sys/fs/cgroup/garimpo.slice/garimpo-worker.slice/garimpo-worker.service
    while :; do
      for pid in $(cat "$unit/cgroup.procs"); do
        case "$(cat "/proc/$pid/comm" 2> /dev/null)" in
          *podman*)
            grep -aqz '^inspect$' "/proc/$pid/cmdline" 2> /dev/null || continue
            kill -STOP "$pid" 2> /dev/null || continue
            if grep -q '^State:.T' "/proc/$pid/status" 2> /dev/null; then
              echo "$pid"
              exit 0
            fi
            ;;
        esac
      done
    done
  '';

  mutantsCargo = pkgs.writeShellScriptBin "cargo" ''
    set -eu
    out="$3/mutants.out"
    mode="$5"
    echo "interfaces: $(tail -n +3 /proc/net/dev | cut -d : -f 1 | tr -d ' ' | tr '\n' ' ')"
    echo "user: $(id -u):$(id -g)"
    echo "capabilities: $(grep CapEff /proc/self/status | cut -f 2)"
    for path in /home /root /var/lib /run/credentials /run/garimpo-batch /etc/shadow; do
      [ ! -e "$path" ] || echo "sees: $path"
    done
    projects=/data/projects
    reports="$(ls "$projects/demo/reports" | wc -l)"
    echo "projects: $(ls "$projects") $(ls "$projects/demo") $reports"
    ! touch /written 2> /dev/null || echo "writes: /"
    mkdir -p "$out/diff"
    printf '[{},{},{}]\n' > "$out/mutants.json"
    printf -- '--- a diff\n' > "$out/diff/one.diff"
    cat ${partialOutcomes} > "$out/outcomes.json"
    echo "tested two mutants"
    if [ "$mode" = hungry ]; then
      until [ -s "/data/projects/demo/reports/$GARIMPO_RUN_ID/outcomes.json" ]; do
        sleep 1
      done
      sh -c 'x=aaaaaaaaaaaaaaaa; while :; do x=$x$x; done' || true
      echo "went on after a test ran out of memory"
      x=aaaaaaaaaaaaaaaa
      while :; do x=$x$x; done
    fi
    while :; do :; done
  '';

  partialOutcomes = pkgs.writeText "garimpo-workstation-outcomes.json" (
    builtins.toJSON {
      outcomes = [
        {
          scenario = "Baseline";
          summary = "Success";
        }
        (mutantOutcome "CaughtMutant" 1)
        (mutantOutcome "MissedMutant" 2)
      ];
    }
  );

  mutantOutcome = summary: line: {
    inherit summary;
    diff_path = "diff/one.diff";
    scenario.Mutant = {
      package = "demo";
      file = "src/lib.rs";
      function.function_name = "answer";
      span = {
        start = {
          inherit line;
          column = 1;
        };
        end = {
          inherit line;
          column = 9;
        };
      };
      replacement = "()";
      genre = "FnValue";
    };
  };

  mutantsImage = pkgs.dockerTools.buildLayeredImage {
    name = "registry.test/demo-mutants";
    tag = "main";
    contents = [
      pkgs.dockerTools.binSh
      pkgs.dockerTools.fakeNss
    ];
    extraCommands = "mkdir -p data tmp";
    config = {
      User = "65532:65532";
      Env = [
        "PATH=${
          pkgs.lib.makeBinPath [
            runnerEntrypoint
            mutantsCargo
            pkgs.bash
            pkgs.coreutils
            pkgs.gnugrep
          ]
        }"
      ];
    };
  };

  awayBudget = {
    inherit cores;
    memoryMiB = 768;
    maxJobs = 3;
  };

  stallsOfTheHostIgnored =
    pkgs.lib.genAttrs [ "cpuStallPercent" "memoryStallPercent" "ioStallPercent" ]
      (_: {
        hold = 99;
        shed = 100;
      });

  shareMachine = {
    imports = [ machine ];
    services.garimpo-worker.ownerBudgets.present = pkgs.lib.mkForce awayBudget;
  };

  checkBatchReaders = pkgs.writeShellApplication {
    name = "check-batch-readers";
    runtimeInputs = [
      pkgs.acl
      pkgs.util-linux
      runnerEntrypoint
    ];
    text = ''
      as_user() {
        local uid="$1"
        shift
        setpriv --reuid="$uid" --regid="$uid" --clear-groups -- "$@"
      }

      check_result() {
        local path="$1" expected
        expected="$(printf '%s\n' user::rw- user:1001:r-- group::--- mask::r-- other::---)"
        test "$(stat -c %u "$path")" = 65532
        test "$(getfacl -cpn "$path")" = "$expected"
        as_user 1001 cat "$path"
        if as_user 1001 test -w "$path"; then exit 1; fi
      }

      check_private() {
        local path="$1"
        test "$(stat -c %a "$path")" = 600
        as_user 65532 cat "$path"
        as_user 1001 stat "$path"
        if as_user 1001 test -r "$path"; then exit 1; fi
      }

      export GARIMPO_DATA_DIR=/shared-batch
      export GARIMPO_PROJECT=demo GARIMPO_TARGET=parser GARIMPO_COMMIT_SHA=deadbeef
      export GARIMPO_WORKER_UID=1001 GARIMPO_TIME_BUDGET_SECONDS=30
      install -d -m 700 -o 1001 -g 1001 "$GARIMPO_DATA_DIR"
      setfacl -m u:65532:rwx,d:u:1001:rwx,d:u:65532:rwx,d:g::---,d:o::--- "$GARIMPO_DATA_DIR"
      project="$GARIMPO_DATA_DIR/projects/demo"
      as_user 1001 mkdir -p "$project"/{corpus/parser,crashes/fuzz,reports/mutation}

      status=0
      GARIMPO_KIND=fuzz GARIMPO_RUN_ID=fuzz MOCK_MODE=crashes \
        as_user 65532 garimpo-job-run ${runnerEntrypoint.mockFuzz} || status=$?
      test "$status" = 77
      hash="$(printf crash-payload-generic | sha256sum | cut -d' ' -f1)"
      crash="$project/crashes/fuzz/parser-deadbeef-crash-$hash"
      check_result "$crash"
      test "$(as_user 1001 cat "$crash")" = crash-payload-generic
      check_private "$project"/corpus/parser/*

      status=0
      GARIMPO_KIND=mutation GARIMPO_RUN_ID=mutation \
        as_user 65532 garimpo-job-run ${runnerEntrypoint.mockMutants} || status=$?
      test "$status" = 2
      check_private "$project/reports/mutation/missed.txt"
      for file in outcomes.json mutants.json diff/0001.diff diff/a/b/c/deep.diff; do
        check_result "$project/reports/mutation/$file"
      done
    '';
  };

  batchMachine = {
    imports = [ machine ];
    virtualisation.diskSize = pkgs.lib.mkForce 6144;
    environment.systemPackages = [
      pkgs.skopeo
      checkBatchReaders
    ];
    environment.etc = {
      "containers/registries.conf".text = ''
        [[registry]]
        location = "127.0.0.1:5000"
        insecure = true
      '';
      "registry-users".text = "puller:$2y$05$.6Q8.sSNEr542Wjnq02NuuLsOVX/I9McmpCNYNjKT2ZU4DoCabVuW";
      "registry-auth" = {
        mode = "0400";
        text = builtins.toJSON {
          auths."127.0.0.1:5000".auth = "cHVsbGVyOnNlY3JldC1vZi10aGUtdGVzdA==";
        };
      };
    };
    services.dockerRegistry = {
      enable = true;
      extraConfig.auth.htpasswd = {
        realm = "test";
        path = "/etc/registry-users";
      };
    };
    services.garimpo-worker.batch = {
      enable = true;
      images = [ "127.0.0.1:5000/demo-mutants:main" ];
      registryAuthFile = "/etc/registry-auth";
    };
  };

  machine = {
    imports = [ self.nixosModules.garimpo-worker ];
    virtualisation = {
      inherit cores;
      memorySize = 3072;
      diskSize = 4096;
      writableStore = true;
      additionalPaths = [ jobs ];
    };
    nix.settings = {
      experimental-features = [ "nix-command" ];
      substituters = pkgs.lib.mkForce [ ];
    };
    boot.kernel.sysctl."vm.panic_on_oom" = pkgs.lib.mkForce 0;
    users.users.alice.isNormalUser = true;
    services.getty.autologinUser = "alice";
    environment.systemPackages = [ python ];
    environment.etc."garimpo-token".text = "pairing-token-of-the-test";

    systemd.services.fake-control-plane = {
      wantedBy = [ "multi-user.target" ];
      before = [ "garimpo-worker.service" ];
      environment.PYTHONPATH = protobufs;
      serviceConfig.ExecStart = "${python}/bin/python3 ${../../scripts/fake-control-plane.py}";
    };

    services.garimpo-worker = {
      enable = true;
      preset = "workstation";
      serverUrl = "http://127.0.0.1:50051";
      tokenFile = "/etc/garimpo-token";
      owner = "alice";
      ownerActiveCommand = ownerActive;
      ownerBudgets = {
        away = awayBudget;
        present = {
          cores = 1;
          memoryMiB = 256;
          maxJobs = 1;
        };
      };
      pressure = stallsOfTheHostIgnored // {
        memoryAvailableMiB = {
          hold = 1000;
          shed = 600;
        };
      };
      resources.memoryHigh = null;
      availabilityGate = {
        hysteresisSeconds = 0;
        intervalSeconds = 1;
        vetoProcesses.exact = [ "a-game" ];
      };
      nixGc.enable = false;
    };
  };

  prelude = ''
    import json
    import time

    BUSY = "while :; do :; done"
    HUNGRY = "x=aaaaaaaaaaaaaaaa; while :; do x=$x$x; done"
    SLICE = "/sys/fs/cgroup/garimpo.slice/garimpo-worker.slice"
    MACHINE_CHECK_SECS = 5
    LEASE_POLL_SECS = 2
    SHED_SETTLE_SECS = 20
    STEADY_SECS = MACHINE_CHECK_SECS + LEASE_POLL_SECS + 1
    next_job = 0


    def queue(script=BUSY, **limits):
        global next_job
        next_job += 1
        drv = machine.succeed(
            f"nix-instantiate ${jobs} --argstr name job-{next_job} --argstr script '{script}'"
        ).strip()
        out = machine.succeed(f"nix-store --query --outputs {drv}").strip()
        spec = json.dumps({"drv": drv, "out": out, "system": "${system}", **limits})
        machine.succeed(f"echo '{spec}' > /srv/{next_job} && mv /srv/{next_job} "
                        f"/srv/queue/{next_job}.json")
        return next_job


    def queue_mutation(package):
        global next_job
        next_job += 1
        spec = json.dumps({"mutation": {
            "target": "demo-mutants",
            "image": "127.0.0.1:5000/demo-mutants:main",
            "package": package,
            "cpu_millicores": 1000,
            "memory_mib": 256,
            "duration_seconds": 3600,
        }})
        machine.succeed(f"echo '{spec}' > /srv/{next_job} && mv /srv/{next_job} "
                        f"/srv/queue/{next_job}.json")
        return next_job


    def events(kind):
        lines = machine.succeed("cat /srv/events.jsonl").splitlines()
        return [event for event in map(json.loads, lines) if event["event"] == kind]


    def ended(job, kind="completed"):
        return next((event for event in events(kind) if event["job"] == job), None)


    def running():
        ended = {event["job"] for kind in ("released", "completed") for event in events(kind)}
        return [event["job"] for event in events("leased") if event["job"] not in ended]


    def wait_for(what, check, timeout=180):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if check():
                return
            time.sleep(0.2)
        raise Exception(f"timed out waiting for {what}: " + machine.succeed(
            "tail -n 20 /srv/events.jsonl; journalctl -u garimpo-worker -n 40 --no-pager"
        ))


    def builds():
        found = machine.succeed(
            f"cat {SLICE}/garimpo-nix-daemon.service/nix-build-uid-*/cgroup.procs || true"
        )
        return found.split()


    def spin():
        command = "systemd-run --quiet --wait --pipe --uid=alice --slice=user.slice"
        done = json.loads(machine.succeed(f"{command} ${python}/bin/python3 ${spin}"))
        print(done)
        return done


    def pace(done):
        return done["loops"] / done["seconds"]


    def spin_without_builds():
        machine.succeed("systemctl freeze garimpo-nix-daemon.service")
        done = spin()
        machine.succeed("systemctl thaw garimpo-nix-daemon.service")
        return done
  '';

  boot =
    name: machine: script:
    pkgs.testers.runNixOSTest {
      inherit name;
      requiredFeatures.kvm = false;
      nodes = { inherit machine; };
      testScript = prelude + script;
    };
in
{
  nixosWorkstationShare = boot "garimpo-workstation-share" shareMachine ''
    machine.wait_for_unit("multi-user.target")
    machine.wait_for_unit("garimpo-worker.service")

    with subtest("logind says if the owner is here"):
        owner = "${logindOwnerActive}"
        machine.wait_until_succeeds(owner)
        machine.succeed("systemctl stop getty@tty1.service autovt@tty1.service")
        machine.wait_until_succeeds(f"code=0; {owner} || code=$?; [ $code -eq 1 ]")

    with subtest("a build over the memory limit dies alone"):
        first, hungry = queue(), queue(HUNGRY)
        wait_for("the hungry job to end", lambda: any(
            event["job"] == hungry and event["outcome"] == "failed"
            for event in events("completed")
        ))
        assert running() == [first], running()
        kills = machine.succeed(f"grep '^oom_kill ' {SLICE}/memory.events").split()[1]
        assert int(kills) >= 1, kills

    with subtest("a build past its time limit ends, and frees its slot and its Nix build"):
        filler = queue()
        wait_for("two builds", lambda: running() == [first, filler] and len(builds()) == 2)
        stuck = queue("echo waiting; while :; do :; done", timeout_secs=10)
        waiting = queue(timeout_secs=5)
        wait_for("the end of the stuck job", lambda: ended(stuck))
        done = ended(stuck)
        print(done)
        assert done["outcome"] == "timed_out", done
        assert "time limit of 10.0s" in done["summary"], done
        assert "job> waiting" in done["summary"], done
        wait_for("the end of the next job", lambda: ended(waiting))
        leased = next(event for event in events("leased") if event["job"] == waiting)
        assert leased["at"] >= done["at"], (done, leased)
        wait_for("no orphaned build", lambda: len(builds()) == 2, 30)
        assert running() == [first, filler], running()

    second, third = filler, queue()
    wait_for("three builds", lambda: len(running()) == 3 and len(builds()) >= 3)

    with subtest("builds run at low priority, inside the worker's memory limit"):
        pids = builds()
        assert len(pids) >= 3, pids
        for pid in pids:
            assert "SCHED_OTHER" in machine.succeed(f"chrt -p {pid}")
            assert "best-effort" in machine.succeed(f"ionice -p {pid}")
            assert machine.succeed(f"ps -o ni= -p {pid}").strip() == "10"
        assert machine.succeed(f"cat {SLICE}/memory.max").strip() == str(960 * 1024 * 1024)
        for group in ("/sys/fs/cgroup/garimpo.slice", SLICE):
            assert machine.succeed(f"cat {group}/cpu.weight").strip() == "10"
            assert machine.succeed(f"cat {group}/cpu.idle").strip() == "0"

    with subtest("the worker can't reach the Nix daemon of the host"):
        worker = machine.succeed("systemctl show --value -p MainPID garimpo-worker").strip()
        machine.fail(f"nsenter -t {worker} -m test -e /nix/var/nix/daemon-socket/socket")
        machine.fail("su alice -s /bin/sh -c 'test -w /run/garimpo-nix-daemon/socket'")

    with subtest("a program of the owner keeps its speed while CI builds"):
        before = spin_without_builds()
        for _ in range(5):
            beside = spin()
            after = spin_without_builds()
            assert running() == [first, second, third], running()
            cpu_share = beside["owner_cpu"] / (beside["owner_cpu"] + beside["ci_cpu"])
            speed = pace(beside) / min(pace(before), pace(after))
            print(f"the owner got {cpu_share:.1%} of the CPU and ran at {speed:.1%} of its speed")
            assert beside["ci_cpu"] > 0, "the builds must want the CPU too"
            if cpu_share >= 0.85 and speed >= 0.8:
                break
            before = after
        assert cpu_share >= 0.85, cpu_share
        assert speed >= 0.8, speed
  '';

  nixosWorkstationSteps = boot "garimpo-workstation-steps" machine ''
    machine.succeed("touch /run/owner-is-here")
    machine.wait_for_unit("multi-user.target")
    machine.wait_for_unit("garimpo-worker.service")

    with subtest("the present budget holds one job"):
        first, second = queue(), queue()
        wait_for("the first job", lambda: running() == [first])
        time.sleep(STEADY_SECS)
        assert running() == [first], running()

    with subtest("the away budget holds three"):
        machine.succeed("rm /run/owner-is-here")
        wait_for("two jobs", lambda: running() == [first, second])
        third = queue()
        wait_for("three jobs", lambda: running() == [first, second, third])
        wait_for("three builds", lambda: len(builds()) >= 3)
        assert events("budget")[-1]["applies"] == "away"

    with subtest("memory pressure sheds the newest job, and only that one"):
        machine.succeed("systemd-run --unit=fill --uid=alice --slice=user.slice "
                        "${python}/bin/python3 ${fillMemory}")
        wait_for("a shed job", lambda: events("released"))
        machine.succeed("systemctl stop fill.service")
        time.sleep(SHED_SETTLE_SECS + 2 * MACHINE_CHECK_SECS)
        released = events("released")
        assert [event["job"] for event in released] == [third], released
        assert released[0]["shed"] and "memory available" in released[0]["reason"], released
        assert running() == [first, second], running()

    with subtest("the owner returns and the job that fits goes on"):
        machine.succeed("touch /run/owner-is-here")
        wait_for("one job", lambda: running() == [first], 30)
        last = events("released")[-1]
        assert last["job"] == second and last["shed"], last
        time.sleep(STEADY_SECS)
        assert running() == [first], running()
  '';

  nixosWorkstationStops = boot "garimpo-workstation-stops" machine ''
    machine.wait_for_unit("multi-user.target")
    machine.wait_for_unit("garimpo-worker.service")

    with subtest("a game stops every job within seconds"):
        first, second = queue(), queue()
        wait_for("two jobs", lambda: running() == [first, second])
        wait_for("two builds", lambda: len(builds()) >= 2)
        assert events("budget")[-1]["applies"] == "away"
        machine.succeed("cp -L $(command -v bash) /tmp/a-game")
        sleep = "${pkgs.coreutils}/bin/sleep"
        started = float(machine.succeed(
            f"date +%s.%N && systemd-run --unit=game /tmp/a-game -c '{sleep} 600; true'"
        ))
        build_procs = f"{SLICE}/garimpo-nix-daemon.service/nix-build-uid-*/cgroup.procs"
        builds_ended = float(machine.succeed(
            f"while grep -qs . {build_procs}; do sleep 0.2; done; date +%s.%N", timeout=60
        ))
        wait_for("no jobs", lambda: running() == [] and builds() == [], 60)
        released = events("released")
        assert sorted(event["job"] for event in released) == [first, second], released
        took = max(builds_ended, *(event["at"] for event in released)) - started
        print(f"every job stopped {took:.0f} s after the game started")
        assert took <= 20, took
        assert not any(event["shed"] for event in released), released
        machine.succeed("systemctl stop game.service")

    with subtest("the owner pauses for a time, and resumes, without root"):
        def ctl(command):
            return machine.succeed(f"su alice -s /bin/sh -c 'garimpo-worker-ctl {command}'")

        third = queue()
        wait_for("the third job", lambda: running() == [third])
        ctl(f"pause {2 * MACHINE_CHECK_SECS}s")
        wait_for("no jobs", lambda: running() == [], 30)
        budgets = events("budget")
        assert any("until 20" in (event["reason"] or "") for event in budgets), budgets
        fourth = queue()
        wait_for("the fourth job after the pause", lambda: running() == [fourth], 60)
        ctl("pause")
        wait_for("no jobs", lambda: running() == [], 30)
        assert "pause: until resumed" in ctl("status")
        fifth = queue()
        time.sleep(STEADY_SECS)
        assert running() == [], running()
        ctl("resume")
        wait_for("the fifth job", lambda: running() == [fifth], 60)
  '';

  nixosWorkstationBatch = boot "garimpo-workstation-batch" batchMachine ''
    JOBS = f"{SLICE}/garimpo-batch.service/jobs"


    def job_log(job):
        return machine.succeed(f"cat /srv/logs/{job} || true")


    def tested_two(job):
        assert not ended(job), f"{ended(job)}: {job_log(job)}"
        return "tested two mutants" in job_log(job)


    machine.wait_for_unit("multi-user.target")
    with subtest("the Kubernetes worker can read the job's private outputs"):
        machine.succeed("check-batch-readers")

    machine.wait_for_unit("docker-registry.service")
    machine.wait_for_open_port(5000)
    machine.succeed("skopeo --insecure-policy copy --authfile /etc/registry-auth "
                    "docker-archive:${mutantsImage} "
                    "docker://127.0.0.1:5000/demo-mutants:main")
    machine.wait_for_unit("garimpo-worker.service")
    machine.succeed("systemctl restart garimpo-batch-images.service")

    with subtest("a mutation run is confined"):
        confined = queue_mutation("confined")
        wait_for("the mutants", lambda: tested_two(confined))
        lines = job_log(confined).splitlines()
        print(job_log(confined))
        assert "interfaces: lo " in lines, lines
        assert "user: 65532:65532" in lines, lines
        assert "capabilities: 0000000000000000" in lines, lines
        assert "projects: demo reports 1" in lines, lines
        assert not any(line.startswith(("sees:", "writes:")) for line in lines), lines

    with subtest("its Podman can't reach the worker's files, the credentials or the network"):
        podman = machine.succeed("systemctl show --value -p MainPID garimpo-batch").strip()
        enter = f"nsenter -t {podman} -m -n"
        machine.succeed(f"{enter} test -d /var/lib/garimpo-batch/data")
        for path in ["/var/lib/garimpo-worker", "/run/credentials", "/etc/garimpo-token",
                     "/etc/registry-auth", "/home", "/root"]:
            seen = machine.succeed(f"{enter} stat -L -c %a {path}").strip()
            assert seen == "0", (path, seen)
        links = machine.succeed(f"{enter} ls /sys/class/net; {enter} cat /proc/net/dev")
        assert "eth" not in links, links
        worker = machine.succeed("systemctl show --value -p MainPID garimpo-worker").strip()
        assert "NoNewPrivs:\t1" in machine.succeed(f"cat /proc/{worker}/status")
        files = machine.succeed("ls -R /run/credentials")
        assert "registry-auth" not in files, files

    with subtest("it runs at low priority, inside its own memory limit and the worker's slice"):
        limits = machine.succeed(f"cat {JOBS}/libpod-*/memory.max").split()
        assert limits == [str(256 * 1024 * 1024)], limits
        checked = 0
        for pid in machine.succeed(f"cat {JOBS}/libpod-*/cgroup.procs").split():
            status, priority = machine.execute(
                f"chrt -p {pid} && ionice -p {pid} && ps -o ni= -p {pid}"
            )
            if status == 0:
                assert "SCHED_OTHER" in priority, priority
                assert "\nbest-effort" in priority, priority
                assert priority.splitlines()[-1].strip() == "10", priority
                checked += 1
        assert checked >= 2, checked

    with subtest("it counts against the budget like a build"):
        second, third = queue(), queue()
        wait_for("three jobs", lambda: running() == [confined, second, third])

    with subtest("a hard veto stops it within seconds and keeps what it tested"):
        machine.succeed("cp -L $(command -v bash) /tmp/a-game")
        started = time.monotonic()
        sleep = "${pkgs.coreutils}/bin/sleep"
        machine.succeed(f"systemd-run --unit=game /tmp/a-game -c '{sleep} 600; true'")
        wait_for("no jobs", lambda: running() == [], 60)
        took = time.monotonic() - started
        print(f"every job stopped {took:.0f} s after the game started")
        assert took <= 30, took
        done = ended(confined)
        print(done)
        assert done["outcome"] == "incomplete", done
        assert "veto process active" in done["summary"], done
        assert "2 / 3 tested, 1 caught, 1 missed" in done["summary"], done
        report = next(event for event in events("artifact") if event["name"] == "report.json")
        assert report["job"] == confined and "--- a diff" in report["text"], report
        machine.fail(f"cat {JOBS}/libpod-*/cgroup.procs | grep .")
        machine.succeed("systemctl stop game.service")

    with subtest("a test out of memory dies alone, and a whole run says so and keeps its results"):
        hungry = queue_mutation("hungry")
        wait_for("the hungry run", lambda: ended(hungry))
        done = ended(hungry)
        print(done)
        assert done["outcome"] == "failed", done
        assert "more than its 256 MiB of memory" in done["summary"], done
        assert "2 / 3 tested, 1 caught, 1 missed" in done["summary"], done
        assert "went on after a test" in job_log(hungry), job_log(hungry)

    with subtest("no container outlives the worker"):
        last = queue_mutation("last")
        wait_for("the last run", lambda: tested_two(last))
        client = machine.succeed("${freezePodmanClient}", timeout=120).strip()
        machine.succeed("systemctl stop garimpo-worker.timer")
        machine.succeed("systemctl stop --no-block garimpo-worker.service")
        time.sleep(2)
        machine.succeed(f"kill -CONT {client}")
        batch_state = "systemctl show --value -p ActiveState garimpo-batch.service"
        wait_for("the end of Podman", lambda: machine.succeed(batch_state) == "inactive\n", 60)
        machine.fail("pgrep --list-name 'conmon|podman|garimpo-job-run' >&2")
        done = ended(last)
        assert "the worker shut down" in done["summary"], done
  '';
}
