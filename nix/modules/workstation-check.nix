{
  self,
  pkgs,
  logindOwnerActive,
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
    import json, multiprocessing, os, time

    SECONDS = 10

    def ci_cpu():
        with open("/sys/fs/cgroup/garimpo.slice/cpu.stat") as stat:
            return int(stat.readline().split()[1]) / 1e6

    def spin(_):
        loops = 0
        end = time.monotonic() + SECONDS
        while time.monotonic() < end:
            for _ in range(1000):
                loops += 1
        return loops, time.process_time()

    before = ci_cpu()
    with multiprocessing.get_context("fork").Pool(${toString cores}) as pool:
        done = pool.map(spin, range(${toString cores}), chunksize=1)
    print(json.dumps({
        "loops": sum(loops for loops, _ in done),
        "owner_cpu": sum(cpu for _, cpu in done),
        "ci_cpu": ci_cpu() - before,
    }))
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
        away = {
          inherit cores;
          memoryMiB = 768;
          maxJobs = 3;
        };
        present = {
          cores = 1;
          memoryMiB = 256;
          maxJobs = 1;
        };
      };
      pressure.memoryAvailableMiB = {
        hold = 1000;
        shed = 600;
      };
      resources.memoryHigh = null;
      availabilityGate = {
        hysteresisSeconds = 0;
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
    next_job = 0


    def queue(script=BUSY):
        global next_job
        next_job += 1
        drv = machine.succeed(
            f"nix-instantiate ${jobs} --argstr name job-{next_job} --argstr script '{script}'"
        ).strip()
        out = machine.succeed(f"nix-store --query --outputs {drv}").strip()
        spec = json.dumps({"drv": drv, "out": out, "system": "${system}"})
        machine.succeed(f"echo '{spec}' > /srv/{next_job} && mv /srv/{next_job} "
                        f"/srv/queue/{next_job}.json")
        return next_job


    def events(kind):
        lines = machine.succeed("cat /srv/events.jsonl").splitlines()
        return [event for event in map(json.loads, lines) if event["event"] == kind]


    def running():
        ended = {event["job"] for kind in ("released", "completed") for event in events(kind)}
        return [event["job"] for event in events("leased") if event["job"] not in ended]


    def wait_for(what, check, timeout=180):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if check():
                return
            time.sleep(1)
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
  '';

  boot =
    name: script:
    pkgs.testers.runNixOSTest {
      inherit name;
      requiredFeatures.kvm = false;
      nodes = { inherit machine; };
      testScript = prelude + script;
    };
in
{
  nixosWorkstationShare = boot "garimpo-workstation-share" ''
    machine.wait_for_unit("multi-user.target")
    machine.wait_for_unit("garimpo-worker.service")

    with subtest("logind says if the owner is here"):
        owner = "${logindOwnerActive}"
        machine.wait_until_succeeds(owner)
        machine.succeed("systemctl stop getty@tty1.service autovt@tty1.service")
        machine.wait_until_succeeds(f"code=0; {owner} || code=$?; [ $code -eq 1 ]")

    alone = spin()

    with subtest("a build over the memory limit dies alone"):
        first, hungry = queue(), queue(HUNGRY)
        wait_for("the hungry job to end", lambda: any(
            event["job"] == hungry and event["outcome"] == "failed"
            for event in events("completed")
        ))
        assert running() == [first], running()
        kills = machine.succeed(f"grep '^oom_kill ' {SLICE}/memory.events").split()[1]
        assert int(kills) >= 1, kills

    second, third = queue(), queue()
    wait_for("three builds", lambda: len(running()) == 3 and len(builds()) >= 3)

    with subtest("builds run at idle priority, inside the worker's memory limit"):
        for pid in builds():
            assert "SCHED_IDLE" in machine.succeed(f"chrt -p {pid}")
            assert "idle" in machine.succeed(f"ionice -p {pid}")
        assert machine.succeed(f"cat {SLICE}/memory.max").strip() == str(960 * 1024 * 1024)
        assert machine.succeed("cat /sys/fs/cgroup/garimpo.slice/cpu.idle").strip() == "1"

    with subtest("the worker can't reach the Nix daemon of the host"):
        worker = machine.succeed("systemctl show --value -p MainPID garimpo-worker").strip()
        machine.fail(f"nsenter -t {worker} -m test -e /nix/var/nix/daemon-socket/socket")
        machine.fail("su alice -s /bin/sh -c 'test -w /run/garimpo-nix-daemon/socket'")

    with subtest("a program of the owner keeps its speed while CI builds"):
        beside = spin()
        assert running() == [first, second, third], running()
        cpu_share = beside["owner_cpu"] / (beside["owner_cpu"] + beside["ci_cpu"])
        speed = beside["loops"] / alone["loops"]
        print(f"the owner got {cpu_share:.1%} of the CPU and ran at {speed:.1%} of its speed")
        assert beside["ci_cpu"] > 0, "the builds must want the CPU too"
        assert cpu_share >= 0.9, cpu_share
        assert speed >= 0.8, speed
  '';

  nixosWorkstationSteps = boot "garimpo-workstation-steps" ''
    machine.succeed("touch /run/owner-is-here")
    machine.wait_for_unit("multi-user.target")
    machine.wait_for_unit("garimpo-worker.service")

    with subtest("the present budget holds one job"):
        first, second = queue(), queue()
        wait_for("the first job", lambda: running() == [first])
        time.sleep(10)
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
        time.sleep(30)
        released = events("released")
        assert [event["job"] for event in released] == [third], released
        assert released[0]["shed"] and "memory available" in released[0]["reason"], released
        assert running() == [first, second], running()

    with subtest("the owner returns and the job that fits goes on"):
        machine.succeed("touch /run/owner-is-here")
        wait_for("one job", lambda: running() == [first], 30)
        last = events("released")[-1]
        assert last["job"] == second and last["shed"], last
        time.sleep(10)
        assert running() == [first], running()

    with subtest("a game stops every job within seconds"):
        machine.succeed("rm /run/owner-is-here")
        fourth = queue()
        wait_for("two jobs", lambda: running() == [first, fourth])
        machine.succeed("cp -L $(command -v bash) /tmp/a-game")
        started = time.monotonic()
        sleep = "${pkgs.coreutils}/bin/sleep"
        machine.succeed(f"systemd-run --unit=game /tmp/a-game -c '{sleep} 600; true'")
        wait_for("no jobs", lambda: running() == [] and builds() == [], 60)
        took = time.monotonic() - started
        print(f"every job stopped {took:.0f} s after the game started")
        assert took <= 20, took
        assert not any(event["shed"] for event in events("released")[-2:])
        machine.succeed("systemctl stop game.service")

    with subtest("the owner pauses for a time, and resumes, without root"):
        def ctl(command):
            return machine.succeed(f"su alice -s /bin/sh -c 'garimpo-worker-ctl {command}'")

        fifth = queue()
        wait_for("the fifth job", lambda: running() == [fifth])
        ctl("pause 20s")
        wait_for("no jobs", lambda: running() == [], 30)
        assert "until 20" in events("budget")[-1]["reason"]
        sixth = queue()
        wait_for("the sixth job after the pause", lambda: running() == [sixth], 60)
        ctl("pause")
        wait_for("no jobs", lambda: running() == [], 30)
        assert "pause: until resumed" in ctl("status")
        seventh = queue()
        time.sleep(10)
        assert running() == [], running()
        ctl("resume")
        wait_for("the seventh job", lambda: running() == [seventh], 60)
  '';
}
