# ADR-002: Off-Hours Desktop (9950X) `garimpo` Worker & `lune` Multi-Arch Strategy

- **Status:** Proposed
- **Date:** 2026-12-12
- **Issue:** [lorenzolfm/ci#7](https://github.com/lorenzolfm/ci/issues/7)
- **Related:** [2026-12-12 CI Audit](audit-2026-12-12.md), [lorenzolfm/ci#3](https://github.com/lorenzolfm/ci/issues/3) (`garimpo` batch offloading), [lorenzolfm/ci#4](https://github.com/lorenzolfm/ci/issues/4) (self-hosted security guardrails), [lorenzolfm/ci#5](https://github.com/lorenzolfm/ci/issues/5) (`homelab-2` runners), [lorenzolfm/ci#6](https://github.com/lorenzolfm/ci/issues/6) (ADR-001 shared Rust + Nix CI)

---

## 1. Context & Empirical Baseline

Two separate capacity questions sit outside the core `homelab-2` PR CI build-out:

1. **Protecting and optionally leveraging the `nixos` workstation:**
   - Hardware (`hosts/desktop/configuration.nix`, `hardware-configuration.nix`): AMD Ryzen 9 9950X (**16 cores / 32 threads**), **60 GiB RAM** + **30 GiB zram swap** (`swapDevices = []`), NVIDIA discrete GPU, LUKS-encrypted NVMe root, `America/Sao_Paulo` timezone, Hyprland (`hyprland-uwsm`) + Steam/GE-Proton/Assetto Corsa/PCSX2/DuckStation (`hosts/desktop/gaming.nix`).
   - It is **10–20× faster** than 2–4 vCPU GitHub-hosted runners and ~2× faster per core than `homelab-2`, and stays powered on continuously (no auto-suspend configured).
   - However, it is the primary interactive work and gaming workstation and holds high-value personal secrets (`/home/lorenzo/.ssh`, `~/.gnupg`, `~/.sparrow`, `/var/lib/sops-nix/key.txt`, personal documents, host Docker daemon). It already runs scheduled maintenance (`borgmatic.timer` daily around `00:05 -03`, `oss-board` at `:07`, `disk-cleanup` at `:17`).
   - Meanwhile, `garimpo` (`lorenzolfm/garimpo`, `docs/design/005-runner-and-isolation.md`) runs on `homelab-2` (24-core Intel i7) with a conservative default budget of **2 concurrent slots, 6 cores (`6000m`), and 8 GiB RAM (`8192Mi`)** so it never starves Kubernetes control-plane services, `postgres`, `bitcoind`, or `lnd`. As `scaffold`, `serialmint`, `garimpo`, and `elo` move nightly `libFuzzer` + full `cargo-mutants` sweeps onto `garimpo` (Issue #3), `homelab-2`'s 6-core budget may become saturated overnight.

2. **Automating `lorenzolfm/lune`'s multi-arch build & Attic caching pipeline:**
   - `lune` is a high-velocity public Rust + Nix repository (**1,485 workflow runs in 14 days**) targeting `x86_64-linux`, `aarch64-linux`, `aarch64-darwin`, and path-filtered `ios` (`xcode-27`, Xcode `27.2` + `iPhone-17` simulator).
   - Inspection of `lune/main/.github/workflows/ci.yml`, `lune/main/flake.nix`, `lune/main/nix/ci-cache.nix`, and recent successful runs on 2026-12-12 (`49014163509`, `49012865516`, `49007761671`, `49006290816`) reveals how `lune` actually behaves today:
     - `lune` **already** has layered `actions/cache` groups (`toolchain`, `checks`, `lint-linux`, `lint-cross`, `release`, `ios`) **and** Tailscale-connected Attic substitution + push (`attic.tail174781.ts.net/main`) on every non-fork job (except `ios`, which sets `USE_ATTIC: "false"`).
     - Its `tested` job verifies `checks.<system>.luned` in Attic via `nix store verify --no-contents` and **skips the entire `daemon` matrix on `push` to `main`** when Attic already holds the tested outputs from the PR run (or from a manual `cache-push`).
     - Actual wall-clock job durations on warm dependency caches (2026-12-12 runs):

| Job | Runner | PR (warm deps) | `push` to `main` | Breakdown / Notes |
|---|---|---:|---:|---|
| `code` | `ubuntu-latest` | 5–10s | 4–6s | Diff classification |
| `tested` | `ubuntu-latest` | **40–43s** | **39–45s** | Installs Nix + Tailscale just to probe Attic; blocks `daemon` start |
| `lint-linux` | `ubuntu-latest` | 203–218s (~3.5m) | 77–83s | Hits Attic on `main` |
| `lint-cross` | `ubuntu-latest` | 145–147s (~2.4m) | 51–60s | Cross-clippy for `aarch64-apple-darwin` on Linux |
| `daemon` (`x86_64-linux`) | `ubuntu-latest` (4 vCPU) | 330–332s (~5.5m) | **skipped** | 36s setup + 272s build/test + 18s Attic push |
| `daemon` (`aarch64-linux`) | `ubuntu-24.04-arm` (4 vCPU) | 288–316s (~5.0m) | **skipped** | 31s setup + 258s build/test + 20s Attic push |
| `daemon` (`aarch64-darwin`) | `macos-latest` (3 vCPU) | **708–804s (~12–13.4m)** | **skipped** | **106s setup + 550s build/test + 41s Attic push** — PR critical path |
| `release` (`x86_64-linux`) | `ubuntu-latest` | skipped | 187–213s (~3.3m) | Runs on `push`/`merge_group` |
| `release` (`aarch64-linux`) | `ubuntu-24.04-arm` | skipped | 165–170s (~2.8m) | Runs on `push`/`merge_group` |
| `release` (`aarch64-darwin`) | `macos-latest` | skipped | **385–421s (~6.7m)** | `main` critical path |
| `ios` | `xcode-27` | 217–269s (~4.0m) | 205–211s (~3.5m) | Path-filtered; requires exact Xcode `27.2`; `USE_ATTIC=false` |

   - Currently, `hosts/common/attic.nix` provides a manual `cache-push` CLI run on `nixos` (`x86_64-linux`) and `macbook` (`aarch64-darwin` + `aarch64-linux` via `hosts/macbook/linux-builder.nix`: 8 cores, 10 GiB RAM, `maxJobs = 2`, 20 GiB `nixos.qcow2`). That manual push is mainly relied upon after `Cargo.lock` / `flake.lock` / `rust-toolchain.toml` bumps or when iterating rapidly on `lune` PRs to bypass `macos-latest`'s 12–13m `daemon` job.
   - Critically, `hosts/darwin/configuration.nix` sets `power.sleep = { display = 30; computer = 60; }` (same on battery and charger), so `macbook` sleeps after 60 minutes of inactivity and is frequently off-tailnet/on the road.

---

## 2. Decisions Summary

1. **Keep `nixos` completely out of daytime PR CI by default.** Do not register GitHub Actions runners on `nixos`, and do not add `nixos` as a synchronous remote Nix builder for daytime PRs. All `x86_64-linux` PR CI belongs on `homelab-2` (Issues #5 and #6).
2. **Design `nixos` as an optional, Phase-2, pull-based off-hours/idle-only `garimpo` worker (never a Kubernetes node).** Enable it only if `homelab-2`'s 6-core `garimpo` budget proves insufficient for overnight fuzzing and full mutation sweeps. When enabled, enforce **four independent layers of workstation protection**:
   - Hard off-hours schedule (`00:30–07:00 America/Sao_Paulo`, after `00:05` `borgmatic`).
   - Continuous local activity/gaming veto + immediate graceful preemption (`Steam`/Proton/emulators, NVIDIA GPU activity, interactive session/fullscreen check, and manual inhibit toggle).
   - Strict systemd cgroup v2 resource containment (`garimpo-worker.slice`: `CPUWeight=10`, `CPUQuota=1600%`, `IOSchedulingClass=idle`, `MemoryHigh=24G`, `MemoryMax=32G`, `OOMScoreAdjust=500`, plus `earlyoom --prefer`).
   - Unprivileged rootless OCI isolation (`podman --network=none --read-only --cap-drop=ALL --user=65532:65532`, never host `docker.sock`, outbound-only Tailscale connection, zero inbound firewall ports, image allowlist `ghcr.io/lorenzolfm/*`).
3. **Keep `lune`'s `aarch64-darwin`, `aarch64-linux`, and `ios` on free public GitHub-hosted runners as the authoritative execution path, eliminate manual `cache-push` toil with an automated GHA `cache-warm` workflow + `homelab-2` `tested`/x86_64 offload, and treat `macbook` strictly as an optional, AC-power-only opportunistic Attic pre-warmer (not a synchronous remote Nix builder).**

---

## 3. Part A: `nixos` Desktop Policy & Off-Hours `garimpo` Worker

### 3.1 Hard Invariant: Zero Daytime PR CI on `nixos`

- `nixos` will **never** register as a GitHub Actions self-hosted runner or `buildbot-nix` daytime worker.
- Rationale:
  - PR CI triggers synchronously during Lorenzo's active coding hours, causing CPU/cache contention (`rust-analyzer`, compilers, browser, audio, video calls), fan acoustic spikes, and disk I/O jitter.
  - `homelab-2` (always-on 24-core Intel i7, LAN-local to Attic on the same NVMe host) already delivers 1–3 min warm-store PR CI for `x86_64-linux` at $0/month (Issues #5 and #6).
  - If `homelab-2` ever saturates for daytime PRs, the agreed escalation path in [audit-2026-12-12.md](audit-2026-12-12.md) is dedicated cloud hardware (Hetzner Server Auction), not degrading the workstation.

### 3.2 Evaluating Topology Options for an Off-Hours `garimpo` Worker

`garimpo`'s v1 control plane (`lorenzolfm/garimpo`) currently runs on `homelab-2` and executes `batch/v1` `Job` pods via `runner::K8sClient` sharing the `ReadWriteOnce` `hostPath` PVC `/mnt/data/garimpo`. However, `garimpo` already defines clean architectural seams: `runner::Runner` (`submit`, `poll`, `cancel`, `read_logs`), `scheduler::CapacityUnit` / `CapacityUnitId`, `IdleCandidate`, `plan_tick_with_idle`, and the bounded graceful-stop protocol (`RequestGracefulStop` → `grace_period` → `ForceKill`).

| Option | How `garimpo` Dispatches to `nixos` | Pros | Cons / Risks | Verdict |
|---|---|---|---|---|
| **A. Join `nixos` as a `kubeadm` worker node** (tainted `off-hours=true:NoSchedule`) | K8s `batch/v1` Jobs scheduled onto `nixos` via `nodeSelector` | Reuses `K8sClient` manifest generator unchanged | **Unacceptable workstation risk:** joins daily desktop to production cluster (`kubelet`, `containerd`, Calico CNI interfering with `nftables`/Docker/gaming networking); desktop reboots/updates cause `NotReady` node alerts; PVC `/mnt/data/garimpo` is `ReadWriteOnce` `hostPath` on `homelab-2` so jobs still cannot mount it without adding NFS/Longhorn; compromises cluster-to-workstation trust boundary | **Reject** |
| **B. Push-based SSH `Runner` from `homelab-2` to `nixos`** | Control plane SSHes into `nixos` over Tailscale and invokes `systemd-run` / `podman` | Simpler control-plane RPC (no worker agent loop) | Requires `homelab-2` pod to hold an SSH private key authorized on `nixos` (breaks least-privilege if `garimpo` pod is compromised; requires opening Calico egress from `garimpo` pod to `nixos:22`); awkward local preemption when user sits down | **Reject** |
| **C. Pull-based `garimpo-worker` daemon on `nixos` (outbound gRPC over Tailscale)** | `nixos` runs a dedicated NixOS systemd service that connects outbound to `garimpo` on `homelab-2` only during allowed off-hours/idle windows, advertises a `CapacityUnitId` (e.g. `nixos-offhours-1`), leases one job at a time, runs it in rootless `podman --network=none`, and uploads artifacts/logs on completion or preemption | **Zero inbound ports on `nixos`**; **no SSH keys on `homelab-2`**; workstation has 100% unilateral sovereignty to stop leasing or preempt immediately on gaming/activity; cleanly maps to `garimpo`'s existing `CapacityUnit` + `StopReason` + `Runner` abstractions; matches `garimpo`'s zero-egress job security invariants | Requires adding a lightweight worker-lease gRPC service + corpus/artifact sync endpoint to `garimpo` (Phase 2 work) | **Recommend** |

### 3.3 Security & Isolation Boundary on `nixos`

Because `nixos` holds Lorenzo's SSH/GPG/Bitcoin keys and `sops-nix` age key, any background worker on `nixos` must uphold **strictly stronger** host isolation than `LocalRunner` (which `garimpo/docs/design/005-runner-and-isolation.md` explicitly marks non-production):

1. **No host Docker socket (`docker.sock`) access:** `nixos` enables `virtualisation.docker.enable = true` (root daemon). Granting `garimpo-worker` membership in the `docker` group is equivalent to host `root`. Instead, run job containers via **rootless `podman`** under a dedicated system user `garimpo-worker` (with dedicated `subUidRanges` / `subGidRanges` and `linger` disabled outside the service).
2. **Parity with `garimpo` K8s Job invariants (`docs/design/005-runner-and-isolation.md`):**
   - `--network=none` (zero network access, including no DNS and no access to LAN or Tailscale).
   - `--read-only` root filesystem.
   - `--user=65532:65532` (non-root, matching `garimpo` OCI images).
   - `--cap-drop=ALL` and `--security-opt=no-new-privileges:true`.
   - `--tmpfs /tmp:rw,noexec,nosuid,nodev,size=256m`.
   - Single bind mount: `--volume /var/lib/garimpo-worker/runs/<run_id>/data:/data:rw,Z,nodev,nosuid`.
   - Hard container ceilings: `--cpus=16 --memory=24g --memory-swap=24g --pids-limit=2048`.
3. **Strict image & project allowlist (enforced locally on `nixos`):**
   - Worker refuses any `RunSpec` whose `image` is not pinned by SHA-256 digest (`@sha256:...`) under `ghcr.io/lorenzolfm/*`.
   - Control plane only enqueues `garimpo` runs from trusted `lorenzolfm` branches/commits (never external fork PRs, per Issue #4).
4. **Systemd unit & filesystem confinement:**
   - Dedicated user `garimpo-worker` (not `lorenzo`, not in `wheel`, no login shell).
   - `ProtectHome=true`, `ProtectSystem=strict`, `ReadWritePaths=/var/lib/garimpo-worker`, `Delegate=true` (for rootless Podman cgroup v2 sub-slices), `DevicePolicy=closed` allowing only `/dev/fuse` (rootless `fuse-overlayfs`) and `/dev/nvidia*` (host-side `nvidia-smi` gate) while passing zero devices into job containers, `ProtectKernelTunables=true`, `ProtectKernelModules=true`, `LockPersonality=true`.
   - Worker auth token managed via `sops-nix` (`hosts/desktop/secrets.yaml`, owner `garimpo-worker`, mode `0400`, scoped strictly to worker-lease + artifact-upload RPCs — never admin permissions).
   - **Zero firewall changes:** outbound Tailscale HTTPS/gRPC to `garimpo.tail174781.ts.net` only; `networking.firewall.interfaces.tailscale0.allowedTCPPorts = [22 7473]` stays untouched.
5. **Disk space protection:**
   - Worker enforces a hard `10 GiB` ceiling on `/var/lib/garimpo-worker` and refuses to claim new runs if `/` usage exceeds `75%` (staying well below `hosts/desktop/disk-cleanup.nix`'s `85%` emergency threshold).
   - Per-run working directories and container layers are pruned after artifact upload.

### 3.4 Zero-Impact Scheduling, Gaming Detection & Resource Containment

To guarantee **zero perceivable impact** during work or gaming — even during late-night gaming sessions — combine four orthogonal controls:

#### 1. Hard Time Window (`00:30–07:00 America/Sao_Paulo`)
- Starts at **`00:30`** (after `borgmatic.timer` at `~00:05` finishes hot backups to `homelab-2` and Contabo) and hard-drains at **`06:55`**, stopping completely by **`07:00`** before morning work begins.
- Implemented via a systemd timer + `RuntimeMaxSec=6h30m` (with `TimeoutStopSec=120s` so `garimpo-worker` receives `SIGTERM` at `07:00`, triggers `garimpo`'s graceful stop protocol to flush corpora/mutant outcomes, and kills any lingering container before exiting).
- **Important:** Do **not** set `Persistent=true` on the start timer (unlike `borgmatic`/`disk-cleanup`), so waking or rebooting `nixos` at 10:00 AM never triggers a catch-up run during work hours!

#### 2. Continuous Local Activity & Gaming Veto (`garimpo-desktop-gate`)
Before leasing a job and every 5 seconds while a job is running, a local gate checks **all** of the following (any single failure vetoes leasing or immediately preempts the active run):

| Signal | Check | Rationale |
|---|---|---|
| **Manual inhibit** | `[ -e /run/garimpo-worker/inhibit ]` or `systemd-inhibit --list` containing `garimpo` | One-command instant pause (`garimpo-desktop pause` / `resume`) |
| **Time window** | Local time (`America/Sao_Paulo`) outside `00:30–06:55` | Defense in depth alongside systemd `RuntimeMaxSec` |
| **Gaming / emulator processes** | `pgrep -f` matching `steamwebhelper\|reaper\|gamescope\|wine64-preloader\|wineserver\|proton\|pcsx2\|DuckStation\|AssettoCorsa` | Covers Steam, GE-Proton (`hosts/desktop/gaming.nix`), PCSX2, and DuckStation AppImage |
| **NVIDIA GPU active** | `nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits` > `15%` OR active non-compositor compute/3D client (`nvidia-smi --query-compute-apps=pid` non-empty) | Catches any game, OBS recording (`obs-studio` is installed), or local ML workload regardless of binary name |
| **Interactive Wayland/Hyprland activity** | If Hyprland IPC is reachable: reject if any window is fullscreen (`hyprctl clients -j`) OR if user session is active/unlocked (once `hypridle` or a lock/idle timestamp hook is enabled, require idle >= 15 min) | Prevents running while Lorenzo is up late coding, watching video, or gaming |
| **Disk & memory headroom** | `/` usage `>= 75%` or `/proc/meminfo` `MemAvailable < 16 GiB` | Never contend with open IDEs/browsers/LLMs left open overnight |

When a running job is vetoed, `garimpo-worker` immediately sends `SIGTERM` to the container (giving `libFuzzer`/`cargo-mutants` up to `15s` to flush corpus/outcomes, or `3s` if gaming/GPU triggered the veto), uploads partial outputs, reports `preempted` to `garimpo`, and pauses leasing until all checks stay green for 10 consecutive minutes (hysteresis prevents thrashing).

#### 3. Cgroup v2 Containment + `earlyoom` Synergy
All `garimpo-worker` processes and spawned rootless `podman` containers live inside `garimpo-worker.slice`:

| Parameter | Value | Why |
|---|---|---|
| `CPUWeight` | `10` (vs default `100`) | Interactive desktop (`user.slice`, weight `100`) gets >90% priority under any contention |
| `CPUQuota` | `1600%` (16 of 32 threads) | Delivers ~8× `homelab-2` per-slot throughput (or 2 slots × 8 threads) while capping sustained PPT/thermals and keeping fan noise quiet overnight |
| `CPUSchedulingPolicy` | `idle` (`SCHED_IDLE`) or `Nice=19` | Kernel only schedules worker threads when no normal desktop thread is runnable |
| `IOSchedulingClass` | `idle` | Matches `disk-cleanup.nix` & `oss-board.nix`; zero NVMe latency impact on desktop I/O |
| `MemoryHigh` | `24G` | Smooth cgroup v2 throttling well below 60 GiB RAM (leaves >= 36 GiB for open browsers/IDEs/caches) |
| `MemoryMax` | `32G` | Hard cgroup ceiling; never pushes the workstation into zram thrashing |
| `MemorySwapMax` | `0` | Prevents fuzzing/ASAN leaks from filling the 30 GiB zram swap |
| `OOMScoreAdjust` | `500` | Kernel OOM killer always sacrifices worker jobs first |
| `earlyoom` `--prefer` | Add `garimpo-worker\|conmon\|cargo-mutants` to `hosts/desktop/configuration.nix` | Ensures `earlyoom` kills worker jobs before `chrome` or `rust-analyzer` |

#### 4. Artifact & Corpus Synchronization Contract
Because `garimpo`'s authoritative store is the `ReadWriteOnce` `hostPath` PVC `/mnt/data/garimpo` on `homelab-2` (`docs/design/003-artifacts-and-storage.md`):
- **Do NOT mount `/mnt/data/garimpo` over NFS onto `nixos`** (adds failure modes, UID mapping headaches, and exposes cluster storage directly to a desktop).
- Instead, extend `garimpo` with two worker-scoped endpoints over Tailscale gRPC/HTTPS:
  1. **Seed pull (pre-run):** Worker fetches a zstd tar stream of `projects/<slug>/corpus/<target>/` (with ETag/digest cache in `/var/lib/garimpo-worker/cache/` so unchanged corpora are not re-downloaded every night).
  2. **Delta & artifact push (post-run / on preemption):** Worker uploads only new corpus inputs (by SHA-256 filename), any crash files (`<target>-<commit>-<kind>-<sha256>`), `outcomes.json` (for `cargo-mutants`), and bounded `run.log` (<= 16 MiB). `garimpo` validates every `RelativePath` through its existing `artifacts::layout::Layout` before committing to `/mnt/data/garimpo` and indexing in Postgres.

### 3.5 Concrete NixOS Module Sketch (`hosts/desktop/garimpo-worker.nix`)

This module is **disabled by default** (`services.garimpoWorker.enable = false;`) until `garimpo` implements the pull-worker lease RPC and `homelab-2`'s baseline nightly capacity is measured:

```nix
# hosts/desktop/garimpo-worker.nix (draft — opt-in, disabled by default)
{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.garimpoWorker;

  gateScript = pkgs.writeShellApplication {
    name = "garimpo-desktop-gate";
    runtimeInputs = with pkgs; [coreutils gawk gnugrep procps systemd jq];
    text = ''
      # 1. Manual pause / inhibit file
      if [ -e /run/garimpo-worker/inhibit ]; then
        exit 1
      fi

      # 2. Hard off-hours window: 00:30..06:55 America/Sao_Paulo
      hhmm="$(TZ=America/Sao_Paulo date +%H%M)"
      if [ "$((10#$hhmm))" -lt 30 ] || [ "$((10#$hhmm))" -ge 655 ]; then
        exit 1
      fi

      # 3. Gaming / emulator / recording processes
      if pgrep -fi 'steamwebhelper|gamescope|wine64-preloader|wineserver|proton|pcsx2|duckstation|assettocorsa|obs' >/dev/null; then
        exit 1
      fi

      # 4. NVIDIA GPU utilization (>15% or active compute apps)
      if [ -x /run/current-system/sw/bin/nvidia-smi ]; then
        gpu_util="$(/run/current-system/sw/bin/nvidia-smi --query-gpu=utilization.gpu --format=csv,noheader,nounits 2>/dev/null | head -n1 | tr -d ' ')"
        if [[ "$gpu_util" =~ ^[0-9]+$ ]] && [ "$gpu_util" -gt 15 ]; then
          exit 1
        fi
        compute_apps="$(/run/current-system/sw/bin/nvidia-smi --query-compute-apps=pid --format=csv,noheader 2>/dev/null | tr -d '[:space:]')"
        if [ -n "$compute_apps" ]; then
          exit 1
        fi
      fi

      # 5. Disk (<75% on /) and memory headroom (>=16 GiB available)
      disk_pct="$(df --output=pcent / | tail -n1 | tr -dc '0-9')"
      if [ "$disk_pct" -ge 75 ]; then
        exit 1
      fi
      mem_avail_kib="$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)"
      if [ "$mem_avail_kib" -lt $((16 * 1024 * 1024)) ]; then
        exit 1
      fi

      exit 0
    '';
  };
in {
  options.services.garimpoWorker = {
    enable = lib.mkEnableOption "strictly off-hours, idle-only garimpo worker";
    package = lib.mkOption {
      type = lib.types.package;
      description = "garimpo-worker binary package";
    };
    controlPlaneUrl = lib.mkOption {
      type = lib.types.str;
      default = "https://garimpo.tail174781.ts.net";
    };
    capacityUnitId = lib.mkOption {
      type = lib.types.str;
      default = "nixos-offhours-1";
    };
  };

  config = lib.mkIf cfg.enable {
    users.groups.garimpo-worker = {};
    users.users.garimpo-worker = {
      isSystemUser = true;
      group = "garimpo-worker";
      home = "/var/lib/garimpo-worker";
      createHome = true;
      subUidRanges = [{startUid = 200000; count = 65536;}];
      subGidRanges = [{startGid = 200000; count = 65536;}];
    };

    sops.secrets."garimpo-worker-token" = {
      owner = "garimpo-worker";
      mode = "0400";
    };

    systemd.slices.garimpo-worker = {
      description = "Strictly throttled off-hours garimpo worker slice";
      sliceConfig = {
        CPUWeight = 10;
        CPUQuota = "1600%"; # max 16 of 32 threads on 9950X
        IOWeight = 10;
        MemoryHigh = "24G";
        MemoryMax = "32G";
        MemorySwapMax = "0";
      };
    };

    systemd.tmpfiles.rules = [
      "d /run/garimpo-worker 0755 root wheel -"
      "d /var/lib/garimpo-worker 0700 garimpo-worker garimpo-worker -"
    ];

    systemd.services.garimpo-worker = {
      description = "Off-hours garimpo fuzzing/mutation worker";
      after = ["network-online.target" "tailscaled.service"];
      wants = ["network-online.target"];
      restartIfChanged = false;
      path = [pkgs.podman pkgs.crun pkgs.fuse-overlayfs pkgs.shadow gateScript];
      serviceConfig = {
        Type = "simple";
        User = "garimpo-worker";
        Group = "garimpo-worker";
        Slice = "garimpo-worker.slice";
        ExecCondition = "${lib.getExe gateScript}";
        ExecStart = lib.concatStringsSep " " [
          "${lib.getExe cfg.package}"
          "--control-plane=${cfg.controlPlaneUrl}"
          "--token-file=${config.sops.secrets."garimpo-worker-token".path}"
          "--capacity-unit=${cfg.capacityUnitId}"
          "--allowed-image-prefix=ghcr.io/lorenzolfm/"
          "--gate-cmd=${lib.getExe gateScript}"
          "--gate-interval-secs=5"
          "--max-disk-gib=10"
        ];
        RuntimeMaxSec = "6h30m"; # hard stop at 07:00 if started at 00:30
        TimeoutStopSec = "120s";
        KillMode = "control-group";

        # Priority & OOM protection
        Nice = 19;
        CPUSchedulingPolicy = "idle";
        IOSchedulingClass = "idle";
        OOMScoreAdjust = 500;

        # Host hardening (keep cgroup v2 Delegate + /dev/fuse for rootless podman
        # and /dev/nvidia* for the host-side gateScript; inner job containers
        # receive zero --device passthrough, --network=none, --read-only, --cap-drop=ALL).
        Delegate = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        ReadWritePaths = ["/var/lib/garimpo-worker"];
        DevicePolicy = "closed";
        DeviceAllow = [
          "/dev/fuse rw"
          "/dev/nvidiactl rw"
          "/dev/nvidia0 rw"
        ];
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        LockPersonality = true;
      };
    };

    systemd.timers.garimpo-worker = {
      description = "Start garimpo-worker strictly during off-hours (00:30 America/Sao_Paulo)";
      wantedBy = ["timers.target"];
      timerConfig = {
        OnCalendar = "*-*-* 00:30:00 America/Sao_Paulo";
        Persistent = false; # NEVER catch up during daytime work hours
        Unit = "garimpo-worker.service";
      };
    };

    # Optional convenience helper for instant manual override:
    environment.systemPackages = [
      (pkgs.writeShellApplication {
        name = "garimpo-desktop";
        runtimeInputs = [pkgs.systemd];
        text = ''
          case "''${1:-status}" in
            pause)
              sudo touch /run/garimpo-worker/inhibit
              sudo systemctl stop garimpo-worker.service || true
              echo "garimpo-worker paused and inhibited until 'garimpo-desktop resume' or reboot."
              ;;
            resume)
              sudo rm -f /run/garimpo-worker/inhibit
              echo "garimpo-worker inhibit cleared (next window: 00:30 America/Sao_Paulo)."
              ;;
            status)
              systemctl status garimpo-worker.service garimpo-worker.timer --no-pager || true
              [ -e /run/garimpo-worker/inhibit ] && echo "INHIBITED" || echo "not inhibited"
              ;;
            *)
              echo "usage: garimpo-desktop [pause|resume|status]" >&2
              exit 2
              ;;
          esac
        '';
      })
    ];
  };
}
```

### 3.6 When Should We Actually Build & Enable This?

**Not before Issue #3 (`garimpo` on `homelab-2`) is running in production.**
- First, measure actual nightly utilization on `homelab-2` (6 cores / 8 GiB default, tunable up to ~10–12 cores overnight when `homelab-2` PR CI is quiet).
- Trigger to build and enable `garimpo-worker` on `nixos`: if combined nightly fuzzing (`scaffold` 13 targets + `elo` + `garimpo`) and full `cargo-mutants` sweeps (`serialmint`, `garimpo`, `elo`) routinely exceed `homelab-2`'s overnight slot capacity or leave `incomplete` mutation runs. At that point, the 9950X (16 threads in `garimpo-worker.slice`) adds ~5–10× overnight mutation/fuzzing throughput at **$0/month** with zero daytime disruption.

---

## 4. Part B: `lune` Multi-Arch (`aarch64-darwin` / `aarch64-linux` / `x86_64-linux` / `ios`) Strategy

### 4.1 Diagnosing Where `lune`'s Time Actually Goes

Contrary to the assumption that `lune` lacks automated Attic integration, `lune/main/.github/workflows/ci.yml` **already** wires Attic + `actions/cache` cleanly on every non-fork job and skips `daemon` via the `tested` job whenever Attic holds `checks.<system>.luned`. The real pain points revealed by inspecting `ci.yml`, `flake.nix`, and 2026-12-12 runs are:

1. **Cold dependency cliffs on `aarch64-darwin` and `aarch64-linux`:** Whenever `Cargo.lock`, `flake.lock`, `rust-toolchain.toml`, or `nix/profiles.nix` changes (or when Attic's 14-day GC in `homelab/apps/attic/app.yaml` evicts an unused platform's `checksDeps` / `releaseDeps`), the next PR on `macos-latest` (3 vCPU) or `ubuntu-24.04-arm` (4 vCPU) misses both `actions/cache` and Attic and pays a long cold build (compiling Rust crates + `libghostty-vt` + `whisper.cpp/ggml`). That is why Lorenzo currently runs manual `cache-push` from `macbook` (`aarch64-darwin` + `aarch64-linux` via `linux-builder`).
2. **`macos-latest` (`aarch64-darwin`) dominates PR wall time even when deps are warm:** `daemon (macos-latest)` takes **708–804s (~12–13.4m)** (106s setup + 550s build & ~1,450 tests + 41s Attic push) compared to 316s on `ubuntu-24.04-arm` and 332s on `ubuntu-latest`.
3. **`tested` adds ~40–45s of serial critical-path overhead** on every PR and `push` because it boots an ephemeral `ubuntu-latest` VM, installs Nix, and joins Tailscale just to run three `nix store verify --no-contents` RPCs against Attic.
4. **All `x86_64-linux` jobs (`lint-linux`, `lint-cross`, `daemon`, `release`) still run on ephemeral 4-vCPU `ubuntu-latest` VMs** instead of `homelab-2` (warm `/nix/store`, LAN-local Attic).
5. **Cross-compilation cannot replace native `daemon` tests:** `lune` already runs `lint-cross` (cross-clippy for `aarch64-apple-darwin` on `x86_64-linux`), but `checks.<system>.luned` executes ~1,450 unit/integration tests and builds native `libghostty-vt` + `ggml` artifacts, which require native `aarch64-darwin` and `aarch64-linux` execution.

### 4.2 Evaluating Multi-Arch Options

| Option | Architecture | PR Latency (`lune`) | Reliability / Ops Burden | Cost | Verdict |
|---|---|---|---|---|---|
| **1. `macbook` as a synchronous remote Nix builder** (`nix.buildMachines` from `homelab-2` over Tailscale SSH) | `homelab-2` dispatches `aarch64-darwin` and `aarch64-linux` (`linux-builder`) derivations to `macbook.tail174781.ts.net` | ~3–5m when MacBook is awake & plugged in; **timeouts/fallbacks** when asleep or off-tailnet | **High fragility:** `hosts/darwin/configuration.nix` sleeps `macbook` after 60m even on AC (`power.sleep.computer = 60`); SSH builds disrupt laptop battery/thermals/fan when Lorenzo is working on it; `linux-builder`'s 20 GiB `nixos.qcow2` disk fills rapidly under 1,485 runs/14d; `nix.buildMachines` fallback behavior mid-eval/build is brittle when the remote host drops mid-derivation | $0/mo | **Reject as synchronous CI path** |
| **2. Self-hosted GHA runner on `macbook`** | GitHub Actions runner installed on personal MacBook | Fast when online | **Unacceptable:** queues indefinitely when MacBook is asleep/on the road; exposes personal laptop to CI execution; requires fork-PR security isolation on macOS | $0/mo | **Reject** |
| **3. Dedicated always-on Mac mini M4 (homelab)** | Always-on Apple Silicon box on LAN with persistent `/nix/store` + LAN Attic | **~2–3m** for `aarch64-darwin` + `aarch64-linux` | High reliability, zero laptop disruption | ~$599–799 capex | **Defer** (only if `lune` PR latency on `macos-latest` becomes a daily blocker after Tier 1+2 optimizations) |
| **4. Hybrid (Recommended): `homelab-2` for `x86_64-linux` + `tested`; Free Public GHA (`ubuntu-24.04-arm`, `macos-latest`, `xcode-27`) fed by Attic + automated `cache-warm` workflow + optional AC-idle `macbook` pre-warmer** | See §4.3 below | `x86_64-linux`: **~1–2m**; `aarch64-linux`: **~4–5m**; `aarch64-darwin`: **~10–12m** on GHA (or **0s skipped** when `macbook` pre-warms Attic); `push` to `main`: **~5–6m**; cold-dep cliffs eliminated | **Zero fragility:** every PR always passes even when `macbook` is closed/offline; zero manual `cache-push` needed; respects all fork-PR security guardrails (Issue #4) | **$0/mo** | **Recommend** |

### 4.3 Concrete Recommended Plan for `lune` Multi-Arch

#### Tier 1 — Immediate, Zero-Hardware-Dependency Improvements (Do First)

1. **Move trusted `x86_64-linux` jobs (`tested`, `lint-linux`, `lint-cross`, `daemon[x86_64-linux]`, `release[x86_64-linux]`) to `homelab-2` (coordinated with Issues #4, #5, #6):**
   - Route to `homelab-2` only when `github.actor == 'lorenzolfm'` AND (`github.event_name != 'pull_request'` OR `github.event.pull_request.head.repo.full_name == github.repository`); fork PRs fall back to `ubuntu-latest`.
   - `tested` drops from **40–45s → ~3–5s** (no Nix install, no Tailscale bootstrap, LAN-local Attic check).
   - `lint-linux`, `lint-cross`, and `daemon[x86_64-linux]` drop from **3.5–5.5m → ~1–2m** with a persistent `/nix/store` and zero WAN NAR uploads (LAN Attic push in <2s).
   - Note: `homelab-2` runner pods must inherit `fs.inotify.max_user_instances >= 1280` (matching `ci.yml` line 608 for parallel `luned` tests).

2. **Keep `aarch64-linux`, `aarch64-darwin`, and `ios` on free public GitHub-hosted runners:**
   - `ubuntu-24.04-arm` (`aarch64-linux`): already ~5m on PR / ~2.8m on `release`, free on public repos, 4 vCPU, zero maintenance.
   - `macos-latest` (`aarch64-darwin`): free on public repos, always available, already integrated with Attic + `actions/cache`.
   - `xcode-27` (`ios`): path-filtered, requires exact Xcode `27.2` + `iPhone-17` simulator runtime (`nix/ios.nix`), ~3.5–4.5m; stays untouched on GHA.

3. **Add an automated `cache-warm.yml` workflow in `lorenzolfm/lune` (eliminates manual `cache-push` for dependency bumps & GC expiry):**
   - **Triggers:**
     - `push` to `main` touching `Cargo.lock`, `Cargo.toml`, `crates/*/Cargo.toml`, `flake.nix`, `flake.lock`, `rust-toolchain.toml`, or `nix/profiles.nix`.
     - `schedule`: weekly (`cron: '0 6 * * 1'`, Monday 03:00 `America/Sao_Paulo`) — refreshes Attic timestamps well inside Attic's **14-day GC retention period** (`homelab/apps/attic/app.yaml`) so `checksDeps`, `releaseDeps`, `libghosttyVt`, and `toolchain` for `aarch64-darwin` and `aarch64-linux` never get garbage-collected during quiet weeks.
     - `workflow_dispatch` for manual one-click warming.
   - **Matrix:** `aarch64-linux` (`ubuntu-24.04-arm`) and `aarch64-darwin` (`macos-latest`) (plus `x86_64-linux` on `homelab-2`).
   - **Action:** Builds only the dependency/toolchain derivations (`ciCache.<system>.toolchain`, `ciCache.<system>.checks`, `ciCache.<system>.release`) — **not** the full test suite — exports missing `actions/cache` groups via `ci-cache-export`, and runs `attic-push`.
   - **Effect:** Replaces 100% of manual `cache-push` invocations after `Cargo.lock`/`flake.lock` bumps at **$0/month**, ensuring every PR starts with warm `checksDeps` + `toolchain` in both `actions/cache` and Attic.

4. **Trim ~30–60s of avoidable setup/push overhead on `macos-latest`:**
   - On `macos-latest`, `attic-push` currently takes ~41s sequentially at the end of `daemon` even when only `checks.aarch64-darwin.luned` (the final tested marker + binary) is new. Verify `attic push` skips already-present `checksDeps`/`toolchain` cheaply via its NAR existence check (already true when `attic` checks remote store paths first, but passing only paths newly realized in this build or skipping `attic-push` on draft PRs further cuts tail latency).
   - Keep `actions/cache` (`toolchain` + `checks`) enabled on `macos-latest`: restoring from GitHub's local cache takes 26s total vs. pulling multi-GB NARs over residential WAN upload from `homelab-2` Attic. **Both layers work best together:** `actions/cache` serves bulk static dependencies (`toolchain`, `checksDeps`, `releaseDeps`) at datacenter speed, while Attic serves cross-branch/cross-machine store paths (`checks.<system>.luned` for the `tested` skip gate and `nixos`/`macbook` local dev pulls).

#### Tier 2 — Optional Opportunistic `macbook` Attic Pre-Warmer (Zero Hard Dependency)

If 11–13m `daemon (macos-latest)` PR wait times still feel too slow during heavy `lune` sprints, use `macbook` (12 cores, 24 GiB RAM) as a **purely opportunistic, pull-initiated Attic pre-warmer** — never as a synchronous remote builder:

- **How it works:**
  1. `macbook` runs a lightweight user `launchd` agent (or explicit `lune` pre-push helper) gated on **all** of:
     - **AC power only:** `pmset -g batt | grep -q 'AC Power'` (never drains battery).
     - **Tailnet & Attic reachable:** `curl -sf --max-time 3 https://attic.tail174781.ts.net/main/nix-cache-info`.
     - **User idle (for background mode):** `ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF/1000000000)}'` >= `600` (10 minutes idle) so it never spins fans during active laptop use.
     - **macOS `aarch64-darwin` only by default:** Do **not** automatically hammer `linux-builder` (`20 GiB` `nixos.qcow2`) in a background loop — `ubuntu-24.04-arm` already runs `aarch64-linux` in ~5m for free. Keep `linux-builder` in `cache-push` strictly for manual/explicit use.
  2. When triggered (either manually via `cache-push . luned` before pushing a PR, or automatically on `main` / watched open PRs while docked and idle), `macbook` builds `.#checks.aarch64-darwin.luned` natively on 12 Apple Silicon cores (~2–3m) and pushes to `homelab:main` Attic using the existing `sops.secrets."attic-push-token"` (`hosts/common/attic.nix`).
  3. **Seamless integration with existing `lune` CI:** Because `lune`'s `tested` job already probes `https://attic.tail174781.ts.net/main` for `checks.aarch64-darwin.luned`, **zero workflow changes are required**:
     - If `macbook` pushed the commit to Attic before `tested` runs → `daemon (macos-latest)` is **skipped (0s)**!
     - If `macbook` is asleep, on battery, or offline → `tested` sees a cache miss and falls back seamlessly to free `macos-latest` on GitHub Actions!
- **Why this beats `nix.buildMachines`:**
  - Never blocks or times out `homelab-2` builds when `macbook` hits `power.sleep.computer = 60` or leaves home Wi-Fi.
  - Requires no inbound SSH key from `homelab-2` to `macbook` (outbound Attic push only, reusing the existing `attic-push-token`).
  - Does not risk filling `linux-builder`'s 20 GiB `nixos.qcow2`.
  - If Lorenzo later adds a dedicated always-on Mac mini M4 to the homelab, the exact same Attic-backed `tested` skip mechanism (or a persistent `nix.buildMachines` entry over LAN Ethernet) drops in with zero redesign.

#### Tier 2 Concrete `nix-darwin` Sketch (`hosts/macbook/lune-cache-warm.nix`, opt-in)

```nix
# hosts/macbook/lune-cache-warm.nix (draft — opt-in, AC-power + idle-only, aarch64-darwin only)
{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.luneCacheWarm;

  atticConfigHome = pkgs.writeTextDir "attic/config.toml" ''
    default-server = "homelab"

    [servers.homelab]
    endpoint = "https://attic.tail174781.ts.net/"
    token-file = "${config.sops.secrets."attic-push-token".path}"
  '';

  warmScript = pkgs.writeShellApplication {
    name = "lune-cache-warm";
    runtimeInputs =
      [config.nix.package]
      ++ (with pkgs; [attic-client coreutils curl findutils gawk git gnugrep jq]);
    text = ''
      # 1. AC power only
      if ! /usr/bin/pmset -g batt | grep -q "AC Power"; then
        exit 0
      fi

      # 2. User idle >= 10 minutes
      idle_secs="$(/usr/sbin/ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF/1000000000); exit}')"
      if [ -z "$idle_secs" ] || [ "$idle_secs" -lt 600 ]; then
        exit 0
      fi

      # 3. Attic reachable over Tailscale
      if ! curl -sSf --max-time 3 -o /dev/null https://attic.tail174781.ts.net/main/nix-cache-info; then
        exit 0
      fi

      # 4. Resolve latest main SHA without touching any user worktree
      sha="$(git ls-remote https://github.com/lorenzolfm/lune.git refs/heads/main | awk '{print $1}')"
      [ -n "$sha" ] || exit 0
      flake="github:lorenzolfm/lune/$sha"

      # 5. Skip if Attic already holds checks.aarch64-darwin.luned and packages.aarch64-darwin.luned
      targets=(
        "$flake#checks.aarch64-darwin.luned"
        "$flake#packages.aarch64-darwin.luned"
      )
      missing=0
      for target in "''${targets[@]}"; do
        out_path="$(nix eval --raw "$target.outPath")"
        if ! nix store verify --no-contents --store https://attic.tail174781.ts.net/main "$out_path" 2>/dev/null; then
          missing=1
        fi
      done
      [ "$missing" -eq 1 ] || exit 0

      # 6. Build at lowest priority and push full build closure (incl. checksDeps/releaseDeps)
      drvs_out="$(nix path-info --derivation "''${targets[@]}")"
      mapfile -t drvs <<<"$drvs_out"
      /usr/bin/nice -n 19 nix build --no-link "''${drvs[@]/%/^*}"

      printf '%s\n' "''${drvs[@]}" \
        | xargs -r nix-store --query --requisites --include-outputs \
        | grep -v '\.drv$' \
        | XDG_CONFIG_HOME=${atticConfigHome} attic push homelab:main --stdin
    '';
  };
in {
  options.services.luneCacheWarm.enable =
    lib.mkEnableOption "opportunistic AC-power idle aarch64-darwin Attic warmer for lune";

  config = lib.mkIf cfg.enable {
    launchd.user.agents.lune-cache-warm = {
      serviceConfig = {
        ProgramArguments = ["${lib.getExe warmScript}"];
        StartInterval = 1800; # check every 30 min; exits in <1s if on battery, active, or already cached
        ProcessType = "Background";
        LowPriorityBackgroundIO = true;
        Nice = 19;
      };
    };
  };
}
```

---

## 5. Phased Implementation Plan & Verification Criteria

| Phase | Scope | Repos Touched | Success / Verification Criteria |
|---|---|---|---|
| **Phase 0 (Now — Policy)** | Enforce `nixos` zero-daytime-CI rule; keep `nixos` unregistered from GHA/PR CI. | `lorenzolfm/ci` (this ADR) | No runner services exist on `nixos`; daytime work and gaming have 0% CI contention. |
| **Phase 1 (Immediate — `lune` Tier 1)** | 1. Add `cache-warm.yml` (dep-change + weekly Monday cron) to `lorenzolfm/lune` to warm `aarch64-darwin` + `aarch64-linux` deps in Attic & `actions/cache`.<br>2. Once `homelab-2` runners are live (Issues #4, #5), route `lune`'s `tested`, `lint-linux`, `lint-cross`, `daemon[x86_64-linux]`, and `release[x86_64-linux]` to `homelab-2` for trusted `lorenzolfm` runs. | `lorenzolfm/lune` | 1. Zero manual `cache-push` runs needed after `Cargo.lock` / `flake.lock` bumps.<br>2. `lune` `tested` job runs in <10s (down from 40–45s); `x86_64-linux` PR jobs finish in <2m.<br>3. Fork PRs still execute exclusively on GitHub-hosted runners. |
| **Phase 2 (Optional — `macbook` Tier 2)** | Enable `hosts/macbook/lune-cache-warm.nix` (opt-in, AC + idle >= 10m + `aarch64-darwin` only) if `main` `release` or `Cargo.lock` warm-up on `macos-latest` needs extra speed. | `lorenzolfm/nixos` | `lune-cache-warm` exits in <1s on battery or while active; when docked & idle, `lune` `main` / PR `checks.aarch64-darwin.luned` hits Attic and skips `daemon (macos-latest)` with zero failure impact when MacBook is offline. |
| **Phase 3 (Conditional — `nixos` Off-Hours `garimpo` Worker)** | Only after Issue #3 runs on `homelab-2` for >= 2 weeks and shows overnight slot saturation: implement pull-worker lease + artifact-delta sync in `lorenzolfm/garimpo`, then enable `hosts/desktop/garimpo-worker.nix`. | `lorenzolfm/garimpo`, `lorenzolfm/nixos` | 1. Worker never runs outside `00:30–07:00 America/Sao_Paulo` (verified across reboots with `Persistent=false`).<br>2. Launching Steam/Proton/PCSX2 or `garimpo-desktop pause` preempts an active job within <= 15s and preserves partial corpora/mutant outcomes.<br>3. `garimpo-worker` containers pass `--network=none`, `--read-only`, `--cap-drop=ALL`, non-root `65532:65532`, and have zero access to `/home/lorenzo`, `/var/lib/sops-nix`, or `/var/run/docker.sock`. |

---

## 6. Risks & Open Questions

1. **Attic 100 GiB NVMe PVC capacity (`homelab/apps/attic/app.yaml`):**
   - `lune` pushes `aarch64-darwin`, `aarch64-linux`, and `x86_64-linux` closures into `homelab:main` (14-day GC retention, no hard Attic size quota). Adding automated weekly `cache-warm.yml` refreshes keeps all three architectures' `checksDeps`/`releaseDeps` pinned continuously (~10–20 GiB deduplicated across zstd chunks). Monitor `/mnt/data/attic` usage on `homelab-2` (~530 GiB free on NVMe) via the existing `/` disk alert.
2. **Hyprland idle detection on `nixos`:**
   - `hosts/desktop/configuration.nix` does not currently run `hypridle`. If `garimpo-worker` ever expands beyond the strict `00:30–07:00` overnight window into daytime "away from keyboard" idle periods, installing `hypridle` (or a Wayland `ext-idle-notify-v1` helper writing `/run/user/1000/idle-since`) should be a hard prerequisite before lifting the time-of-day restriction.
3. **Residential upload bandwidth for `macos-latest` Attic pulls:**
   - `lune`'s dual-layer cache (`actions/cache` for heavy static deps + Attic for incremental/tested outputs) already insulates `macos-latest` from pulling multi-GB closures over residential uplink. Keep `actions/cache` intact rather than replacing it with Attic-only on GitHub-hosted ARM/macOS runners.
4. **Escalation threshold for a dedicated Mac mini:**
   - If `lune`'s 12–13m `daemon (macos-latest)` PR wait time remains a recurring workflow bottleneck even after `x86_64-linux` drops to ~1–2m and cold-dep cliffs are eliminated, a dedicated always-on Mac mini M4 on the homelab LAN (not the personal `macbook`) is the clean long-term solution.
