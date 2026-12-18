# ADR-002: Off-Hours Desktop (9950X) `garimpo` Worker & `lune` Multi-Arch Strategy

- **Status:** Proposed
- **Date:** 2026-12-12
- **Issue:** [lorenzolfm/garimpo#7](https://github.com/lorenzolfm/garimpo/issues/7)
- **Related:** [2026-12-12 CI Audit](audit-2026-12-12.md), [lorenzolfm/garimpo#3](https://github.com/lorenzolfm/garimpo/issues/3) (`garimpo` batch offloading), [lorenzolfm/garimpo#4](https://github.com/lorenzolfm/garimpo/issues/4) (self-hosted security guardrails), [lorenzolfm/garimpo#5](https://github.com/lorenzolfm/garimpo/issues/5) (`homelab-2` runners), [lorenzolfm/garimpo#6](https://github.com/lorenzolfm/garimpo/issues/6) (ADR-001 shared Rust + Nix CI)

---

## 1. Context & Empirical Baseline

Two separate capacity questions sit outside the core `homelab-2` PR CI build-out:

1. **Protecting and optionally leveraging the `nixos` workstation:**
   - Hardware (`hosts/desktop/configuration.nix`, `hardware-configuration.nix`): AMD Ryzen 9 9950X (**16 cores / 32 threads**), **60 GiB RAM** + **30 GiB zram swap** (`swapDevices = []`), NVIDIA discrete GPU, LUKS-encrypted NVMe root, `America/Sao_Paulo` timezone, Hyprland (`hyprland-uwsm`) + Steam/GE-Proton/Assetto Corsa/PCSX2/DuckStation (`hosts/desktop/gaming.nix`).
   - It is **10–20× faster** than 2–4 vCPU GitHub-hosted runners and ~2× faster per core than `homelab-2`, and stays powered on continuously (no auto-suspend configured).
   - However, it is the primary interactive work and gaming workstation and holds high-value personal secrets (`/home/lorenzo/.ssh`, `~/.gnupg`, `~/.sparrow`, `/var/lib/sops-nix/key.txt`, personal documents, host Docker daemon). It already runs scheduled maintenance (`borgmatic.timer` daily at `00:00` + up to `10m` randomized delay, `oss-board` at `:07`, `disk-cleanup` at `:17`).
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
2. **Design `nixos` as an optional, Phase-3, pull-based off-hours/idle-only `garimpo` worker (never a Kubernetes node).** Enable it only if `homelab-2`'s 6-core `garimpo` budget proves insufficient for overnight fuzzing and full mutation sweeps. When enabled, enforce **four independent layers of workstation protection**:
   - Hard off-hours schedule (`00:30–07:00 America/Sao_Paulo`, retrying every 15m inside `00:30–06:30`, draining cleanly at `06:55`, with a hard `06:59` stop timer and `borgmatic.service` guard).
   - Continuous fail-closed local activity/gaming veto + immediate graceful preemption (`Steam`/Proton/emulators/OBS without false positives on `obsidian`, fail-closed NVIDIA GPU utilization + compute/3D client check, and manual inhibit / `systemd-inhibit` override; a separate `lorenzo` user-session Hyprland publisher is required before any future daytime expansion).
   - Strict systemd cgroup v2 resource containment (`garimpo-worker.slice`: `CPUWeight=10`, `CPUQuota=1600%`, `IOSchedulingClass=idle`, `MemoryHigh=24G`, `MemoryMax=32G`, `MemorySwapMax=0`, `OOMScoreAdjust=500`).
   - Unprivileged rootless OCI isolation (`podman --network=none --read-only --cap-drop=ALL --security-opt=no-new-privileges:true --user=65532:65532 --userns=keep-id:uid=65532,gid=65532 --init`, never host `docker.sock`, outbound-only Tailscale connection, zero inbound firewall ports, digest-pinned `ghcr.io/lorenzolfm/*` allowlist).
3. **Keep `lune`'s `aarch64-darwin`, `aarch64-linux`, and `ios` on free public GitHub-hosted runners as the authoritative execution path, eliminate manual `cache-push` toil with an automated GHA `cache-warm` workflow + `homelab-2` `tested`/x86_64 offload, and treat `macbook` strictly as an optional, AC-power-only opportunistic Attic pre-warmer (not a synchronous remote Nix builder).**

---

## 3. Part A: `nixos` Desktop Policy & Off-Hours `garimpo` Worker

Garimpo's [Nix binary cache](worker.md#binary-cache-uploads) accepts outputs from successful
builds on pushes to the project's default branch. The job lease authorizes the upload.
The off-hours fuzzing and mutation jobs proposed here receive no cache target. The Attic
configuration in Part B belongs to `lune`'s separate multi-architecture workflow.

### 3.1 Hard Invariant: Zero Daytime PR CI on `nixos`

- `nixos` will **never** register as a GitHub Actions self-hosted runner or `buildbot-nix` daytime worker.
- Rationale:
  - PR CI triggers synchronously during Lorenzo's active coding hours, causing CPU/cache contention (`rust-analyzer`, compilers, browser, audio, video calls), fan acoustic spikes, and disk I/O jitter.
  - With a warm Nix store, the always-on 24-core Intel i7 on `homelab-2` already delivers
    1–3 min PR CI for `x86_64-linux` at $0/month (Issues #5 and #6).
  - If `homelab-2` ever saturates for daytime PRs, the agreed escalation path in [audit-2026-12-12.md](audit-2026-12-12.md) is dedicated cloud hardware (Hetzner Server Auction), not degrading the workstation.

### 3.2 Evaluating Topology Options for an Off-Hours `garimpo` Worker

`garimpo`'s v1 control plane (`lorenzolfm/garimpo`) currently runs on `homelab-2` and executes `batch/v1` `Job` pods via `runner::K8sClient` sharing the `ReadWriteOnce` `hostPath` PVC `/mnt/data/garimpo`. However, `garimpo` already defines clean architectural seams: `runner::Runner` (`submit`, `poll`, `cancel`, `read_logs`), `scheduler::CapacityUnit` / `CapacityUnitId`, `IdleCandidate`, `plan_tick_with_idle`, and the bounded graceful-stop protocol (`RequestGracefulStop` → `grace_period` → `ForceKill`).

| Option | How `garimpo` Dispatches to `nixos` | Pros | Cons / Risks | Verdict |
|---|---|---|---|---|
| **A. Join `nixos` as a `kubeadm` worker node** (tainted `off-hours=true:NoSchedule`) | K8s `batch/v1` Jobs scheduled onto `nixos` via `nodeSelector` | Reuses `K8sClient` manifest generator unchanged | **Unacceptable workstation risk:** joins daily desktop to production cluster (`kubelet`, `containerd`, Calico CNI interfering with `nftables`/Docker/gaming networking); desktop reboots/updates cause `NotReady` node alerts; PVC `/mnt/data/garimpo` is `ReadWriteOnce` `hostPath` on `homelab-2` so jobs still cannot mount it without adding NFS/Longhorn; compromises cluster-to-workstation trust boundary | **Reject** |
| **B. Push-based SSH `Runner` from `homelab-2` to `nixos`** | Control plane SSHes into `nixos` over Tailscale and invokes `systemd-run` / `podman` | Simpler control-plane RPC (no worker agent loop) | Requires `homelab-2` pod to hold an SSH private key authorized on `nixos` (breaks least-privilege if `garimpo` pod is compromised; requires opening Calico egress from `garimpo` pod to `nixos:22`); awkward local preemption when user sits down | **Reject** |
| **C. Pull-based `garimpo-worker` daemon on `nixos` (outbound gRPC over Tailscale)** | `nixos` runs a dedicated NixOS systemd service that connects outbound to `garimpo` on `homelab-2` only during allowed off-hours/idle windows, advertises a `CapacityUnitId` (e.g. `nixos-offhours-1`), leases one job at a time, runs it in rootless `podman --network=none`, and uploads artifacts/logs on completion or preemption | **Zero inbound ports on `nixos`**; **no SSH keys on `homelab-2`**; workstation has 100% unilateral sovereignty to stop leasing or preempt immediately on gaming/activity; cleanly maps to `garimpo`'s existing `CapacityUnit` + `StopReason` + `Runner` abstractions; matches `garimpo`'s zero-egress job security invariants | Requires adding a lightweight worker-lease + fencing gRPC service, digest pinning, and bounded corpus/artifact sync endpoints to `garimpo` (Phase 3 work) | **Recommend** |

### 3.3 Security & Isolation Boundary on `nixos`

Because `nixos` holds Lorenzo's SSH/GPG/Bitcoin keys and `sops-nix` age key, any background worker on `nixos` must uphold **strictly stronger** host isolation than `LocalRunner` (which `garimpo/docs/design/005-runner-and-isolation.md` explicitly marks non-production):

1. **No host Docker socket (`docker.sock`) access:** `nixos` enables `virtualisation.docker.enable = true` (root daemon). Granting `garimpo-worker` membership in the `docker` group is equivalent to host `root`. Instead, run job containers via **rootless `podman`** under a dedicated system user `garimpo-worker` (with dedicated `subUidRanges` / `subGidRanges` starting at `200000:65536` — verified disjoint from `lorenzo`'s `100000:65536` — and `linger` disabled outside the service). Use NixOS's capability-bearing `/run/wrappers/bin/newuidmap` and `/run/wrappers/bin/newgidmap` wrappers (never shadow them with unprivileged `pkgs.shadow` on `PATH`) and native Linux 6.x kernel `overlayfs` inside user namespaces (no `fuse-overlayfs` or `/dev/fuse` required).
2. **Parity with `garimpo` K8s Job invariants (`docs/design/005-runner-and-isolation.md`):**
   - `--network=none` (zero network access, including no DNS and no access to LAN or Tailscale).
   - `--read-only` root filesystem.
   - `--user=65532:65532` together with `--userns=keep-id:uid=65532,gid=65532` (maps host `garimpo-worker` directly to container `65532:65532`, so `/data` is writable by the non-root container process and readable/prunable on the host without `podman unshare` or host root).
   - `--init` (using `pkgs.catatonit` so PID 1 inside the container reliably forwards `SIGTERM` to child fuzzers/mutants during preemption instead of silently ignoring it until `SIGKILL`, and reaps zombie processes).
   - `--rm` and `--pull=never` (worker explicitly pulls and verifies the digest-pinned OCI image before starting the `--network=none` container).
   - `--cap-drop=ALL` and `--security-opt=no-new-privileges:true` (seccomp defaults to Podman's `RuntimeDefault` profile).
   - `--tmpfs /tmp:rw,noexec,nosuid,nodev,size=256m`.
   - Single bind mount: `--volume /var/lib/garimpo-worker/runs/<run_id>/data:/data:rw,nodev,nosuid` (omit SELinux `:Z`, which is unused on NixOS).
   - Hard container ceilings: `--cpus` = `min(RunSpec.cpu_millicores / 1000, 16)`, `--memory` = `min(RunSpec.memory_mib, 20 GiB)` (leaving `>= 4 GiB` headroom below the slice's `MemoryHigh=24G` for `garimpo-worker` and `conmon`), `--memory-swap=<same>` (disables swap), and `--pids-limit=2048`.
3. **Strict image & project allowlist (enforced locally on `nixos`):**
   - Worker parses `RunSpec.image` structurally as an OCI reference (never a raw string-prefix check that could be bypassed by path traversal or tag-only refs): registry MUST equal `ghcr.io`, namespace MUST equal `lorenzolfm`, repository name MUST match `^[a-z0-9._-]+$`, and a SHA-256 digest (`@sha256:[0-9a-f]{64}`) is mandatory (tag-only references are rejected).
   - Because `garimpo` today resolves refs to image tags (`:sha-<commit>`, `docs/design/004-project-config.md`), Phase 3 MUST add control-plane digest resolution/pinning before dispatching runs to `nixos`.
   - Control plane only enqueues `garimpo` runs from trusted `lorenzolfm` branches/commits (never external fork PRs, per Issue #4).
4. **Systemd unit & filesystem confinement:**
   - Dedicated user `garimpo-worker` (not `lorenzo`, not in `wheel`, no login shell).
   - `PrivateTmp = true`, `RuntimeDirectory = "garimpo-worker-runtime"`, `RuntimeDirectoryMode = "0700"` (setting `XDG_RUNTIME_DIR=/run/garimpo-worker-runtime` so rootless Podman has a confined writable runtime directory), `ProtectHome = true`, `ProtectSystem = "strict"`, `ReadWritePaths = ["/var/lib/garimpo-worker"]`, `Delegate = true` (for rootless Podman cgroup v2 sub-slices), `DevicePolicy = "closed"` allowing only `/dev/nvidiactl` and `/dev/nvidia0` (for the host-side `nvidia-smi` gate) while passing zero `--device` flags into job containers, `ProtectKernelTunables = true`, `ProtectKernelModules = true`, `LockPersonality = true`, `SystemCallArchitectures = "native"`, `RestrictAddressFamilies = ["AF_UNIX" "AF_INET" "AF_INET6"]`.
   - **Explicit `NoNewPrivileges` tradeoff:** Do **not** set `NoNewPrivileges = true` on the outer `garimpo-worker.service` unit because `PR_SET_NO_NEW_PRIVS` strips the `cap_setuid`/`cap_setgid` file capabilities on `/run/wrappers/bin/newuidmap` and `/run/wrappers/bin/newgidmap`, breaking rootless user namespaces. Instead, enforce `--security-opt=no-new-privileges:true` on every inner job container while confining the outer unit with dedicated UID, `ProtectHome=true`, `ProtectSystem=strict`, `PrivateTmp=true`, and `DevicePolicy=closed`.
   - Worker auth token managed via `sops-nix` (`hosts/desktop/secrets.yaml`, owner `garimpo-worker`, mode `0400`, scoped strictly to its single `CapacityUnitId`'s worker-lease + artifact-upload RPCs — never admin permissions).
   - **Zero firewall changes:** outbound Tailscale HTTPS/gRPC to `garimpo.tail174781.ts.net` only; `networking.firewall.interfaces.tailscale0.allowedTCPPorts = [22 7473]` stays untouched.
5. **Disk space protection:**
   - Worker enforces a hard `10 GiB` ceiling on `/var/lib/garimpo-worker` and refuses to claim new runs if `/` usage exceeds `75%` (staying well below `hosts/desktop/disk-cleanup.nix`'s `85%` emergency threshold).
   - Per-run working directories and container layers are pruned after artifact upload.

### 3.4 Zero-Impact Scheduling, Gaming Detection & Resource Containment

To guarantee **zero perceivable impact** during work or gaming — even during late-night gaming sessions — combine four orthogonal controls:

#### 1. Hard Time Window (`00:30–07:00 America/Sao_Paulo`)
- Starts strictly inside **`00:30–06:30`** (after `borgmatic.timer` at `00:00` + up to `10m` randomized delay finishes hot backups to `homelab-2` and Contabo) and drains at **`06:55`**, exiting cleanly (`0`) before **`07:00`** so morning work starts with zero worker processes and zero false `systemd --failed` units.
- **Avoid single-shot starvation and `RuntimeMaxSec` drift:**
  - Trigger `garimpo-worker.service` every 15 minutes inside `00:30..06:30 America/Sao_Paulo` (`Persistent = false`). If Lorenzo is still gaming at `00:30`, `ExecCondition` cleanly skips startup and the timer retries at `00:45`, `01:00`, etc. (if already active, systemd coalesces the trigger as a no-op). Because `Persistent = false`, waking or rebooting `nixos` at 10:00 AM never triggers a catch-up run during work hours.
  - Have `garimpo-worker` exit cleanly with status `0` once `06:55` arrives and its active run finishes draining (instead of relying on `RuntimeMaxSec` as the normal shutdown mechanism, which marks the systemd unit `failed` every morning and does not enforce a wall-clock `07:00` cutoff if the service was ever started manually at `02:00`).
  - Pair it with a dedicated hard safety-net **`garimpo-worker-stop.timer`** at **`06:59:00 America/Sao_Paulo`** (`Persistent = false`) invoking `systemctl stop garimpo-worker.service` with `TimeoutStopSec = "45s"`, guaranteeing every process in `garimpo-worker.slice` is terminated strictly before `07:00:00` regardless of start time. Keep `RuntimeMaxSec = "6h30m"` strictly as an abnormal fallback ceiling.

#### 2. Continuous Local Activity & Gaming Veto (`garimpo-desktop-gate`)
Before leasing a job and every 5 seconds while a job is running, a **fail-closed** local gate checks **all** of the following (any single failure, missing tool, or unparseable reading vetoes leasing or immediately preempts the active run):

| Signal | Check | Rationale |
|---|---|---|
| **Manual inhibit** | `[ -e /run/garimpo-worker/inhibit ]` OR `systemd-inhibit --list --no-legend` containing `garimpo` | One-command instant pause (`garimpo-desktop pause` / `resume`) or ad-hoc `systemd-inhibit --why=garimpo ...` |
| **Backup contention** | `systemctl is-active --quiet borgmatic.service` | Avoids NVMe/network contention if a bi-weekly Borg repository check runs past `00:30` |
| **Time window** | Local time (`America/Sao_Paulo`) validated as 4 digits and outside `00:30–06:55` | Defense in depth alongside systemd start/stop timers |
| **Gaming / emulator / recording processes** | Exact process-name match (`pgrep -xi`) for `obs` and `reaper` (avoids matching `obsidian`, which is installed on `nixos`) plus targeted command-line match (`pgrep -fi`) for `steamwebhelper\|gamescope\|wine64-preloader\|wineserver\|proton-ge\|/proton\|pcsx2\|duckstation\|assettocorsa` | Covers Steam, GE-Proton (`hosts/desktop/gaming.nix`), PCSX2, DuckStation AppImage, and OBS Studio without false positives on `obsidian` |
| **NVIDIA GPU active (fail-closed)** | Require `/run/current-system/sw/bin/nvidia-smi` present and succeeding (on NVML driver/library version mismatch after an unrebooted `nixos-rebuild switch`, fail closed rather than assuming idle); inspect **all** NVIDIA GPUs and fail closed if any reading is non-numeric or `> 15%`; reject if `nvidia-smi --query-compute-apps=pid` is non-empty OR if `nvidia-smi pmon -c 1` reports any non-compositor graphics/compute (`G`/`C`) client | Catches CUDA/ML workloads **and** Vulkan/OpenGL/DXVK games (which appear as `G` graphics processes, not compute apps, even on pause/loading screens with `< 15%` GPU util) |
| **Interactive Wayland/Hyprland activity (privileged-boundary split)** | Because `garimpo-worker` runs as a confined system user (`ProtectHome=true`), it **cannot** read Lorenzo's Hyprland socket (`/run/user/1000/hypr/`). While constrained strictly to `00:30–07:00`, the time window + process/GPU veto is the enforced boundary; before any future expansion outside `00:30–07:00`, add a tiny `lorenzo` `systemd.user.services` publisher that writes an atomic, timestamped state file (fullscreen flag + `hypridle` idle timestamp) into `/run/garimpo-worker/session-state`, with `gateScript` failing closed if the file is stale while a graphical session is active | Keeps `garimpo-worker` completely isolated from `/run/user/1000` and `/home/lorenzo` while preventing silent fail-open IPC assumptions |
| **Disk & memory headroom** | Parse `/` usage and `/proc/meminfo` `MemAvailable` as explicit unsigned integers (fail closed on parse error); reject if disk `>= 75%` or `MemAvailable < 16 GiB` | Never contend with open IDEs/browsers/LLMs left open overnight |

When a running job is vetoed, `garimpo-worker` immediately sends `SIGTERM` to the container (forwarded via `--init` / `catatonit`, giving `libFuzzer`/`cargo-mutants` up to `15s` to flush corpus/outcomes, or `3s` if gaming/GPU triggered the veto), uploads partial outputs, reports `preempted` to `garimpo`, and pauses leasing until all checks stay green for 10 consecutive minutes (hysteresis enforced inside `garimpo-worker`'s own poll loop to prevent thrashing).

#### 3. Cgroup v2 Containment + `earlyoom` Synergy
All `garimpo-worker` processes and spawned rootless `podman` containers live inside `garimpo-worker.slice`:

| Parameter | Value | Why |
|---|---|---|
| `CPUWeight` | `10` (vs default `100`) | Interactive desktop (`user.slice`, weight `100`) gets >90% priority under any contention |
| `CPUQuota` | `1600%` (16 of 32 threads) | Delivers ~8× `homelab-2` per-slot throughput (or 2 slots × 8 threads) while capping sustained PPT/thermals and keeping fan noise quiet overnight |
| `CPUSchedulingPolicy` | `idle` (`SCHED_IDLE`) + `Nice=19` | Kernel only schedules worker threads when no normal desktop thread is runnable |
| `IOSchedulingClass` | `idle` | Matches `disk-cleanup.nix` & `oss-board.nix`; zero NVMe latency impact on desktop I/O |
| `MemoryHigh` | `24G` | Smooth cgroup v2 throttling well below 60 GiB RAM (leaves >= 36 GiB for open browsers/IDEs/caches) |
| `MemoryMax` | `32G` | Hard cgroup ceiling; never pushes the workstation into zram thrashing |
| `MemorySwapMax` | `0` | Prevents fuzzing/ASAN leaks from filling the 30 GiB zram swap |
| `OOMScoreAdjust` | `500` | Inherited by every process inside job containers (including arbitrarily-named `libFuzzer` target binaries), giving them higher `oom_score` than `chrome`/`rust-analyzer` (`0` + `earlyoom --prefer`'s `+300`) so both kernel OOM and `earlyoom` always sacrifice worker jobs first |
| `earlyoom` `--prefer` | Optionally add `cargo-mutants` to `hosts/desktop/configuration.nix` | Secondary hint (note `earlyoom --prefer` matches 15-char process `comm` names, so `OOMScoreAdjust=500` on the service is the authoritative guard for arbitrary fuzz target binaries) |

#### 4. Pull-Worker Lease, Fencing & Artifact Synchronization Contract
Because `garimpo`'s authoritative store is Postgres + the `ReadWriteOnce` `hostPath` PVC `/mnt/data/garimpo` on `homelab-2` (`docs/design/003-artifacts-and-storage.md`):
- **Do NOT mount `/mnt/data/garimpo` over NFS onto `nixos`** (adds failure modes, UID mapping headaches, and exposes cluster storage directly to a desktop).
- Extend `garimpo` with worker-scoped Tailscale gRPC/HTTPS endpoints enforcing strict **lease fencing and bounded I/O**:
  1. **Bounded lease + heartbeat + monotonic fencing token (`lease_id`):**
     - Worker advertises its single `CapacityUnitId` (`nixos-offhours-1`) and leases at most one run at a time with a bounded lease TTL (e.g., `60s`), renewed via heartbeats every `15s` while the local gate is green.
     - Postgres records `(run_id, capacity_unit_id, lease_id, lease_expires_at)`. If `nixos` crashes, reboots, or loses Tailscale mid-run, the control plane expires the lease after `lease_expires_at`, transitions the run to `failed` (`worker_lost`), and releases the `CapacityUnitId` so no zombie run can deadlock scheduling.
     - Every worker transition (`Heartbeat`, `CommitArtifacts`, `CompleteRun`) uses a conditional Postgres write (`WHERE run_id = $1 AND lease_id = $2 AND state IN ('running', 'stopping')`) and checks `rows_affected == 1`. A partitioned worker reconnecting after lease expiry is rejected cleanly and can never overwrite a terminal or superseded run.
  2. **Bounded seed pull (pre-run):**
     - Worker fetches a zstd tar stream of `projects/<slug>/corpus/<target>/` (with ETag/digest cache in `/var/lib/garimpo-worker/cache/`).
     - Worker enforces hard decompression limits (`max_corpus_bytes`, `max_corpus_files`) and rejects any tar entry that is not a plain regular file or whose path is absolute or contains `..` (no symlinks, hardlinks, devices, or special files).
  3. **Bounded, authenticated delta & artifact push (post-run / on preemption):**
     - Worker uploads only new corpus inputs (named by lowercase hex SHA-256), crash files (`<target>-<commit>-<kind>-<sha256>`), `outcomes.json` (for `cargo-mutants`), and bounded `run.log` (`<= 16 MiB`).
     - Control plane authenticates the worker token against the run's `(capacity_unit_id, run_id, lease_id)`, enforces hard per-file and total upload byte/file caps (`max_corpus_bytes`, `max_corpus_files`, `max_crash_bytes`, `max_log_bytes = 16 MiB`), verifies every path via `artifacts::layout::Layout`, verifies SHA-256 content digests match crash/corpus filenames, and commits atomically (stage + `fsync` + rename) before indexing in Postgres.

### 3.5 Concrete NixOS Module Sketch (`hosts/desktop/garimpo-worker.nix`)

This module is **disabled by default** (`services.garimpoWorker.enable = false;`) until `garimpo` implements the pull-worker lease RPC + digest pinning and `homelab-2`'s baseline nightly capacity is measured:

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
    runtimeInputs = with pkgs; [coreutils gawk gnugrep procps systemd];
    text = ''
      # 1. Manual pause file or systemd-inhibit lock mentioning garimpo
      if [ -e /run/garimpo-worker/inhibit ]; then
        exit 1
      fi
      inhibitors="$(systemd-inhibit --list --no-legend)"
      if grep -qi 'garimpo' <<<"$inhibitors"; then
        exit 1
      fi

      # 2. Never contend with nightly borgmatic backup (incl. bi-weekly repo checks)
      if systemctl is-active --quiet borgmatic.service; then
        exit 1
      fi

      # 3. Hard off-hours window: 00:30..06:55 America/Sao_Paulo
      hhmm="$(TZ=America/Sao_Paulo date +%H%M)"
      if [[ ! "$hhmm" =~ ^[0-9]{4}$ ]]; then
        exit 1
      fi
      if [ "$((10#$hhmm))" -lt 30 ] || [ "$((10#$hhmm))" -ge 655 ]; then
        exit 1
      fi

      # 4. Gaming / emulator / recording processes (exact match for short names
      # so `obs` never falsely matches `obsidian`)
      if pgrep -xi 'obs|reaper' >/dev/null; then
        exit 1
      fi
      if pgrep -fi 'steamwebhelper|gamescope|wine64-preloader|wineserver|proton-ge|/proton|pcsx2|duckstation|assettocorsa' >/dev/null; then
        exit 1
      fi

      # 5. NVIDIA GPU utilization (>15%) or active compute/3D client — fail-closed
      nvidia_smi="/run/current-system/sw/bin/nvidia-smi"
      if [ ! -x "$nvidia_smi" ]; then
        exit 1
      fi
      gpu_utils="$("$nvidia_smi" --query-gpu=utilization.gpu --format=csv,noheader,nounits)"
      if [ -z "$gpu_utils" ]; then
        exit 1
      fi
      while IFS= read -r util; do
        util="$(printf '%s' "$util" | tr -d '[:space:]')"
        if [[ ! "$util" =~ ^[0-9]+$ ]] || [ "$util" -gt 15 ]; then
          exit 1
        fi
      done <<<"$gpu_utils"

      compute_apps="$("$nvidia_smi" --query-compute-apps=pid --format=csv,noheader | tr -d '[:space:]')"
      if [ -n "$compute_apps" ]; then
        exit 1
      fi
      # Catch Vulkan/OpenGL/DXVK games (type G) even on pause/loading screens
      pmon_out="$("$nvidia_smi" pmon -c 1)"
      gpu_clients="$(awk '!/^#/ && $2 ~ /^[0-9]+$/ && $3 ~ /[CG]/ && $NF !~ /^(Hyprland|Xwayland|gnome-shell|Xorg)$/' <<<"$pmon_out")"
      if [ -n "$gpu_clients" ]; then
        exit 1
      fi

      # 6. Disk (<75% on /) and memory headroom (>=16 GiB available) — fail-closed
      disk_pct="$(df --output=pcent / | tail -n1 | tr -dc '0-9')"
      if [[ ! "$disk_pct" =~ ^[0-9]+$ ]] || [ "$disk_pct" -ge 75 ]; then
        exit 1
      fi
      mem_avail_kib="$(awk '/^MemAvailable:/ {print $2; exit}' /proc/meminfo)"
      if [[ ! "$mem_avail_kib" =~ ^[0-9]+$ ]] || [ "$mem_avail_kib" -lt $((16 * 1024 * 1024)) ]; then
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
      # Disjoint from lorenzo's 100000:65536 range in /etc/sub{u,g}id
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
      "d /run/garimpo-worker 0755 root root -"
      "d /var/lib/garimpo-worker 0700 garimpo-worker garimpo-worker -"
    ];

    systemd.services.garimpo-worker = {
      description = "Off-hours garimpo fuzzing/mutation worker";
      after = ["network-online.target" "tailscaled.service"];
      wants = ["network-online.target"];
      restartIfChanged = false;
      # /run/wrappers first so rootless podman invokes NixOS's capability-bearing
      # newuidmap/newgidmap wrappers (never unprivileged pkgs.shadow).
      # Linux 6.x supports native kernel overlayfs inside userns (no fuse-overlayfs).
      path = ["/run/wrappers" pkgs.podman pkgs.crun pkgs.catatonit gateScript];
      environment = {
        XDG_RUNTIME_DIR = "/run/garimpo-worker-runtime";
      };
      serviceConfig = {
        Type = "simple";
        User = "garimpo-worker";
        Group = "garimpo-worker";
        Slice = "garimpo-worker.slice";
        RuntimeDirectory = "garimpo-worker-runtime";
        RuntimeDirectoryMode = "0700";
        ExecCondition = "${lib.getExe gateScript}";
        ExecStart = lib.concatStringsSep " " [
          "${lib.getExe cfg.package}"
          "--control-plane=${cfg.controlPlaneUrl}"
          "--token-file=${config.sops.secrets."garimpo-worker-token".path}"
          "--capacity-unit=${cfg.capacityUnitId}"
          "--allowed-image-registry=ghcr.io"
          "--allowed-image-namespace=lorenzolfm"
          "--require-image-digest"
          "--gate-cmd=${lib.getExe gateScript}"
          "--gate-interval-secs=5"
          "--hysteresis-secs=600"
          "--drain-exit-on-window-end"
          "--max-container-memory-gib=20"
          "--max-disk-gib=10"
        ];
        # Normal shutdown is clean exit 0 at 06:55 drain; 06:59 stop timer enforces
        # the hard 07:00 wall-clock cutoff; RuntimeMaxSec is an abnormal fallback only.
        RuntimeMaxSec = "6h30m";
        TimeoutStopSec = "45s";
        KillMode = "control-group";

        # Priority & OOM protection (OOMScoreAdjust=500 is inherited by all
        # container children, including arbitrarily-named fuzz target binaries)
        Nice = 19;
        CPUSchedulingPolicy = "idle";
        IOSchedulingClass = "idle";
        OOMScoreAdjust = 500;

        # Host hardening: NoNewPrivileges is intentionally omitted on the outer unit
        # so /run/wrappers/bin/new{u,g}idmap retain cap_set{u,g}id; every inner job
        # container enforces --security-opt=no-new-privileges:true, --cap-drop=ALL,
        # --userns=keep-id:uid=65532,gid=65532, --init, --network=none, --read-only,
        # and zero --device passthrough.
        Delegate = true;
        PrivateTmp = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        ReadWritePaths = ["/var/lib/garimpo-worker"];
        DevicePolicy = "closed";
        DeviceAllow = [
          "/dev/nvidiactl rw"
          "/dev/nvidia0 rw"
        ];
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        LockPersonality = true;
        SystemCallArchitectures = "native";
        RestrictAddressFamilies = ["AF_UNIX" "AF_INET" "AF_INET6"];
      };
    };

    systemd.timers.garimpo-worker = {
      description = "Start garimpo-worker strictly during off-hours (00:30–06:30 America/Sao_Paulo)";
      wantedBy = ["timers.target"];
      timerConfig = {
        # Retry every 15m inside the window so late-night gaming past 00:30 does not
        # skip the entire night; systemd coalesces triggers while already active.
        OnCalendar = [
          "*-*-* 00:30,45:00 America/Sao_Paulo"
          "*-*-* 01..05:00/15:00 America/Sao_Paulo"
          "*-*-* 06:00,15,30:00 America/Sao_Paulo"
        ];
        Persistent = false; # NEVER catch up during daytime work hours
        Unit = "garimpo-worker.service";
      };
    };

    systemd.services.garimpo-worker-stop = {
      description = "Hard 07:00 wall-clock stop safety net for garimpo-worker";
      serviceConfig = {
        Type = "oneshot";
        ExecStart = "${pkgs.systemd}/bin/systemctl stop garimpo-worker.service";
      };
    };

    systemd.timers.garimpo-worker-stop = {
      description = "Enforce hard stop of garimpo-worker before 07:00 America/Sao_Paulo";
      wantedBy = ["timers.target"];
      timerConfig = {
        OnCalendar = "*-*-* 06:59:00 America/Sao_Paulo";
        Persistent = false;
        Unit = "garimpo-worker-stop.service";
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
              echo "garimpo-worker inhibit cleared (next check during 00:30–06:30 America/Sao_Paulo)."
              ;;
            status)
              systemctl status garimpo-worker.service garimpo-worker.timer garimpo-worker-stop.timer --no-pager || true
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
   - Route to `homelab-2` **only** on allowlisted same-repo events (`github.event_name == 'push' || github.event_name == 'workflow_dispatch' || github.event_name == 'schedule' || (github.event_name == 'pull_request' && github.event.pull_request.head.repo.full_name == github.repository)`); fork PRs (even if re-run by `lorenzolfm`) fall back to `ubuntu-latest`. *(Updated per `#204` / `lorenzolfm/homelab#704` to drop the `lorenzolfm`-only actor gate while Lorenzo is the sole human contributor; `#203` tracks a multi-contributor trust policy.)*
   - **Critical `lune` + `homelab` integration invariants (verified against `lune/ci.yml`, `lune/nix/ci-cache.nix`, and `homelab/apps/attic/app.yaml`):**
     - **Never trust PR-controlled `runner` labels:** `lune`'s `tested` job currently reads `runner` strings from `.#testedTargets` in the checked-out `flake.nix`. When routing `x86_64-linux` to `homelab-2`, compute `daemon`'s `runs-on` from the workflow-side trusted guard (never allowing a PR's `flake.nix` to select a self-hosted runner), and run `tested` itself on `homelab-2` only when that same trusted guard passes.
     - **Gate ephemeral-VM bootstrap steps on `homelab-2`:** Skip `cachix/install-nix-action`, `tailscale/github-action`, and `actions/cache/(restore|save)` when running on a persistent `homelab-2` runner pod (`runner.environment != 'self-hosted'`), and update `lune/nix/ci-cache.nix`'s `workflowAuditJq` in lockstep so `checks.x86_64-linux.ci-cache` stays green.
     - **Attic `Host` header constraint:** `homelab/apps/attic/app.yaml` sets `allowed-hosts = ["attic.tail174781.ts.net"]` (any other `Host` header returns HTTP `400`). Reaching Attic over the cluster LAN without Tailscale requires either adding the cluster-internal service hostname (e.g. `attic.default.svc.cluster.local`) to `allowed-hosts` in `homelab/apps/attic/app.yaml` or resolving `attic.tail174781.ts.net` internally to the Attic service/VIP.
     - **Inotify headroom:** `homelab-2` runner pods must inherit `fs.inotify.max_user_instances >= 1280` from the host kernel (matching `ci.yml` line 608 so `sudo sysctl` is never invoked inside a non-root pod).
   - `tested` drops from **40–45s → ~3–5s** (no Nix install, no Tailscale bootstrap, LAN-local Attic check).
   - `lint-linux`, `lint-cross`, and `daemon[x86_64-linux]` drop from **3.5–5.5m → ~1–2m** with a persistent `/nix/store` and zero WAN NAR uploads (LAN Attic push in <2s).

2. **Keep `aarch64-linux`, `aarch64-darwin`, and `ios` on free public GitHub-hosted runners:**
   - `ubuntu-24.04-arm` (`aarch64-linux`): already ~5m on PR / ~2.8m on `release`, free on public repos, 4 vCPU, zero maintenance.
   - `macos-latest` (`aarch64-darwin`): free on public repos, always available, already integrated with Attic + `actions/cache`.
   - `xcode-27` (`ios`): path-filtered, requires exact Xcode `27.2` + `iPhone-17` simulator runtime (`nix/ios.nix`), ~3.5–4.5m; stays untouched on GHA.

3. **Add an automated `cache-warm.yml` workflow in `lorenzolfm/lune` (eliminates GC/TTL cold-dep cliffs & manual `cache-push` toil):**
   - **Triggers (avoid duplicating `ci.yml` on `push` to `main`):**
     - Do **not** trigger `cache-warm.yml` on `push` to `main` for `Cargo.lock`/`flake.lock` changes: `lune`'s existing `ci.yml` **already** runs `lint-linux`, `lint-cross`, `daemon`, and `release` on every non-docs `push` to `main` and exports all `actions/cache` groups (`toolchain`, `checks`, `release`, `lint-linux`, `lint-cross`) plus pushes to Attic. A duplicate `push` trigger in `cache-warm.yml` would double-run heavy `macos-latest` and `ubuntu-24.04-arm` builds concurrently with `ci.yml` and race on identical `actions/cache/save` keys.
     - `schedule`: **twice-weekly** (`cron: '0 6 * * 1,4'`, Monday & Thursday 03:00 `America/Sao_Paulo`) — safely beats **both** GitHub Actions' **7-day unused `actions/cache` eviction TTL** (and 10 GiB repo cache LRU churn) **and** Attic's **14-day GC retention period** (`homelab/apps/attic/app.yaml`), so `checksDeps`, `releaseDeps`, `libghosttyVt`, and `toolchain` for `aarch64-darwin` and `aarch64-linux` stay continuously warm even during quiet weeks.
     - `workflow_dispatch` (with an optional `ref` input) for one-click manual warming — e.g., pre-warming a large `Cargo.lock` / `flake.lock` bump PR branch before running the full test matrix.
   - **Matrix:** `aarch64-linux` (`ubuntu-24.04-arm`) and `aarch64-darwin` (`macos-latest`) (plus `x86_64-linux` on `homelab-2` if desired).
   - **Flake output & audit parity (required before wiring `cache-warm.yml`):**
     - In `lune/flake.nix` today, `ciCache.<system>.<group>` evaluates to a **list of store path strings** (`map (drv: drv.outPath) drvs`, `nix/ci-cache.nix`), **not** a buildable flake derivation (`nix build .#ciCache.<system>.toolchain` fails). Expose buildable derivation targets (e.g., `ciCacheDrvs.<system>.{toolchain,checks,release}` or a `linkFarm` per group) so `cache-warm.yml` builds only the dependency/toolchain derivations — **not** the full test suite — then exports missing `actions/cache` groups via `ci-cache-export` and runs `attic-push`.
     - Extend `lune/nix/ci-cache.nix`'s `workflowAuditJq` to audit `cache-warm.yml` alongside `ci.yml` so `actions/cache` keys (`hashFiles(...)` including `nix/tla.nix`, `nix/profiles.nix`, etc.) can never silently drift out of sync.
   - **Effect:** Eliminates GC/TTL cold-dep cliffs and replaces manual `cache-push` toil at **$0/month**, ensuring PRs start with warm `checksDeps` + `toolchain` in both `actions/cache` and Attic.

4. **Trim ~30–60s of avoidable setup/push overhead on `macos-latest`:**
   - On `macos-latest`, `attic-push` currently takes ~41s sequentially at the end of `daemon` even when only `checks.aarch64-darwin.luned` (the final tested marker + binary) is new. Verify `attic push` skips already-present `checksDeps`/`toolchain` cheaply via its NAR existence check (already true when `attic` checks remote store paths first, but passing only paths newly realized in this build or skipping `attic-push` on draft PRs further cuts tail latency).
   - Keep `actions/cache` (`toolchain` + `checks`) enabled on `macos-latest`: restoring from GitHub's local cache takes 26s total vs. pulling multi-GB NARs over residential WAN upload from `homelab-2` Attic. **Both layers work best together:** `actions/cache` serves bulk static dependencies (`toolchain`, `checksDeps`, `releaseDeps`) at datacenter speed, while Attic serves cross-branch/cross-machine store paths (`checks.<system>.luned` for the `tested` skip gate and `nixos`/`macbook` local dev pulls).

#### Tier 2 — Optional Opportunistic `macbook` Attic Pre-Warmer (Zero Hard Dependency)

If 11–13m `daemon (macos-latest)` PR wait times still feel too slow during heavy `lune` sprints, use `macbook` (12 cores, 24 GiB RAM) as a **purely opportunistic, pull-initiated Attic pre-warmer** — never as a synchronous remote builder:

- **Be explicit about what background `main` warming vs. explicit pre-push `cache-push` each accelerate:**
  - **Skipping `daemon (macos-latest)` on an active PR (0s):** Requires pushing that PR's exact `checks.aarch64-darwin.luned` to Attic *before* `tested` runs — done on demand via `cache-push . luned` (or an explicit opt-in pre-push helper) while iterating on `macbook`.
  - **Background `launchd` `lune-cache-warm` (`refs/heads/main`):** Keeps `macbook`'s local `/nix/store` and Attic continuously warm for `aarch64-darwin` `checksDeps`, `releaseDeps`, and latest `main` builds whenever `macbook` is docked and idle (note: on a normal PR merge to `main`, `checks.aarch64-darwin.luned` already hits Attic because `flake.nix` sets `LUNE_BUILT = "1"` on a content-addressed `testSrc`, whereas `packages.aarch64-darwin.luned` embeds `self.lastModified` and `release` starts immediately on `push` to `main`, typically before a 30-minute poll fires).
- **How it works:**
  1. `macbook` runs a lightweight user `launchd` agent gated on **all** of:
     - **Single-instance `flock` lock:** Prevents overlap with manual invocations.
     - **AC power only (checked at startup AND every 15s during builds):** `pmset -g batt | grep -q 'AC Power'` (never drains battery).
     - **User idle >= 10 minutes (checked at startup AND every 15s during builds):** `ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF/1000000000); exit}'` validated as an integer `>= 600`.
     - **Bounded CPU + mid-build preemption:** Multi-user macOS `nix-daemon` runs `_nixbld*` builders in its own root launchd daemon and **ignores** client `nice -n 19` and `ProcessType = "Background"`. Therefore `lune-cache-warm` MUST pass explicit `--max-jobs 1 --cores 4` to `nix build` and run a bounded watchdog loop (max 30m) that sends `SIGTERM` to `nix build` (cancelling the `nix-daemon` build) within <= 15s if the Mac switches to battery or the user returns.
     - **Tailnet & Attic reachable:** `curl -sSf --max-time 3 -o /dev/null https://attic.tail174781.ts.net/main/nix-cache-info`.
     - **macOS `aarch64-darwin` only by default:** Do **not** automatically hammer `linux-builder` (`20 GiB` `nixos.qcow2`) in a background loop — `ubuntu-24.04-arm` already runs `aarch64-linux` in ~5m for free. Keep `linux-builder` in `cache-push` strictly for manual/explicit use.
  2. When triggered, `macbook` builds only the missing `aarch64-darwin` target(s) and pushes `lune`'s curated `.#cached.aarch64-darwin` store paths (matching `lune/flake.nix`'s `attic-push` instead of the raw `.drv` closure so Attic's 100 GiB PVC is not bloated with `src`/`testSrc`/intermediate outputs on every commit) using the existing `sops.secrets."attic-push-token"` (`hosts/common/attic.nix`).
  3. **Seamless integration with existing `lune` CI:** Because `lune`'s `tested` job already probes `https://attic.tail174781.ts.net/main` for `checks.aarch64-darwin.luned`, **zero workflow changes are required**:
     - If `macbook` pushed a commit's `checks.aarch64-darwin.luned` to Attic before `tested` runs (e.g. via `cache-push . luned`) → `daemon (macos-latest)` is **skipped (0s)**!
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
      ++ (with pkgs; [attic-client coreutils curl flock gawk git gnugrep jq]);
    text = ''
      # Single-instance guard across launchd and manual invocations
      exec 9>"''${TMPDIR:-/tmp}/lune-cache-warm.lock"
      flock -n 9 || exit 0

      is_ac_and_idle() {
        local batt ioreg_out idle_secs
        batt="$(/usr/bin/pmset -g batt)" || return 1
        grep -q "AC Power" <<<"$batt" || return 1
        ioreg_out="$(/usr/sbin/ioreg -c IOHIDSystem)" || return 1
        idle_secs="$(awk '/HIDIdleTime/ {print int($NF/1000000000); exit}' <<<"$ioreg_out")"
        [[ "$idle_secs" =~ ^[0-9]+$ ]] && [ "$idle_secs" -ge 600 ]
      }

      # 1-2. AC power only + user idle >= 10 minutes
      is_ac_and_idle || exit 0

      # 3. Attic reachable over Tailscale
      curl -sSf --max-time 3 -o /dev/null https://attic.tail174781.ts.net/main/nix-cache-info || exit 0

      # 4. Resolve latest main SHA without touching any user worktree (validate 40-hex SHA)
      ls_remote="$(git ls-remote --refs https://github.com/lorenzolfm/lune.git refs/heads/main)"
      sha="$(awk '$2 == "refs/heads/main" {print $1; exit}' <<<"$ls_remote")"
      [[ "$sha" =~ ^[0-9a-f]{40}$ ]] || exit 0
      flake="github:lorenzolfm/lune/$sha"

      # 5. Collect only targets missing from Attic (avoid re-fetching/building already-cached outputs)
      targets=(
        "$flake#checks.aarch64-darwin.luned"
        "$flake#packages.aarch64-darwin.luned"
      )
      missing_targets=()
      for target in "''${targets[@]}"; do
        out_path="$(nix eval --raw "$target.outPath")"
        if ! nix store verify --no-contents --store https://attic.tail174781.ts.net/main "$out_path" 2>/dev/null; then
          missing_targets+=("$target")
        fi
      done
      [ "''${#missing_targets[@]}" -gt 0 ] || exit 0

      # 6. Build only missing targets with bounded cores; multi-user nix-daemon ignores client
      # nice/ProcessType, so --cores and a bounded watchdog cancelling on battery/activity are required.
      drvs_out="$(nix path-info --derivation "''${missing_targets[@]}")"
      mapfile -t drvs <<<"$drvs_out"

      nix build --no-link --max-jobs 1 --cores 4 "''${drvs[@]/%/^*}" &
      build_pid=$!
      cleanup() {
        if kill -0 "$build_pid" 2>/dev/null; then
          kill -TERM "$build_pid" 2>/dev/null || true
          wait "$build_pid" 2>/dev/null || true
        fi
      }
      trap cleanup EXIT

      # Bounded watchdog: max 120 ticks * 15s = 30m build ceiling
      ticks=0
      while kill -0 "$build_pid" 2>/dev/null; do
        if ! is_ac_and_idle || [ "$ticks" -ge 120 ]; then
          kill -TERM "$build_pid" 2>/dev/null || true
          wait "$build_pid" 2>/dev/null || true
          exit 0
        fi
        sleep 15
        ticks=$((ticks + 1))
      done
      wait "$build_pid"
      trap - EXIT

      # 7. Push only lune's curated cached.aarch64-darwin store paths realized locally
      # (plain assignments so set -e catches eval/jq errors, matching hosts/common/attic.nix)
      cached_json="$(nix eval --json "$flake#cached.aarch64-darwin")"
      cached_lines="$(jq -er '.[]' <<<"$cached_json")"
      mapfile -t cached_paths <<<"$cached_lines"
      built=()
      for path in "''${cached_paths[@]}"; do
        if [ -e "$path" ]; then
          built+=("$path")
        fi
      done
      [ "''${#built[@]}" -gt 0 ] || exit 0
      XDG_CONFIG_HOME=${atticConfigHome} attic push homelab:main "''${built[@]}"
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
| **Phase 0 (Now — Policy)** | Enforce `nixos` zero-daytime-CI rule; keep `nixos` unregistered from GHA/PR CI. | `lorenzolfm/garimpo` (this ADR) | No runner services exist on `nixos`; daytime work and gaming have 0% CI contention. |
| **Phase 1 (Immediate — `lune` Tier 1)** | 1. Expose buildable `ciCacheDrvs.<system>.<group>` targets in `lune/flake.nix`, extend `nix/ci-cache.nix` audit, and add `cache-warm.yml` (twice-weekly Mon/Thu cron + `workflow_dispatch`) to keep `aarch64-darwin` + `aarch64-linux` deps warm across GHA's 7-day cache TTL and Attic's 14-day GC.<br>2. Once `homelab-2` runners are live (Issues #4, #5), update Attic `allowed-hosts` (or internal DNS) and route `lune`'s `tested`, `lint-linux`, `lint-cross`, `daemon[x86_64-linux]`, and `release[x86_64-linux]` to `homelab-2` for same-repo non-fork runs (gating VM-bootstrap steps and never trusting PR-supplied `runner` labels). | `lorenzolfm/lune`, `lorenzolfm/homelab` | 1. `checks.x86_64-linux.ci-cache` audits both `ci.yml` and `cache-warm.yml`; zero cold-dep cliffs after quiet weeks or manual `cache-push` toil.<br>2. `lune` `tested` job runs in <10s (down from 40–45s); `x86_64-linux` PR jobs finish in <2m.<br>3. Fork PRs still execute exclusively on GitHub-hosted runners. |
| **Phase 2 (Optional — `macbook` Tier 2)** | Enable `hosts/macbook/lune-cache-warm.nix` (opt-in, AC + idle >= 10m + bounded `--cores 4` + 15s watchdog cancel + `aarch64-darwin` curated `cached` push) if local/Attic `main` dependency warming on `macbook` is desired alongside explicit `cache-push . luned`. | `lorenzolfm/nixos` | `lune-cache-warm` exits in <1s on battery or while active, cancels an in-flight `nix build` within <= 15s if unplugged or user resumes activity, and causes zero CI failure when MacBook is offline. |
| **Phase 3 (Conditional — `nixos` Off-Hours `garimpo` Worker)** | Only after Issue #3 runs on `homelab-2` for >= 2 weeks and shows overnight slot saturation: implement digest-pinned `RunSpec.image`, pull-worker lease + heartbeat + fencing (`lease_id`), and bounded artifact-delta sync in `lorenzolfm/garimpo`, then enable `hosts/desktop/garimpo-worker.nix`. | `lorenzolfm/garimpo`, `lorenzolfm/nixos` | 1. Worker never runs outside `00:30–07:00 America/Sao_Paulo` (verified across reboots with `Persistent=false`, late-night retry inside `00:30–06:30`, clean exit at `06:55` drain, and `06:59` hard stop timer).<br>2. Launching Steam/Proton/PCSX2/OBS (without false positives on Obsidian) or `garimpo-desktop pause` preempts an active job within <= 15s via `--init` `SIGTERM` forwarding and preserves partial corpora/mutant outcomes.<br>3. `garimpo-worker` containers enforce `--network=none`, `--read-only`, `--cap-drop=ALL`, `--security-opt=no-new-privileges:true`, `--userns=keep-id:uid=65532,gid=65532`, digest-pinned `ghcr.io/lorenzolfm/*` images, and zero access to `/home/lorenzo`, `/var/lib/sops-nix`, or `/var/run/docker.sock`. |

---

## 6. Risks & Open Questions

1. **Attic 100 GiB NVMe PVC capacity (`homelab/apps/attic/app.yaml`):**
   - `lune` pushes `aarch64-darwin`, `aarch64-linux`, and `x86_64-linux` closures into `homelab:main` (14-day GC retention, no hard Attic size quota). Adding automated twice-weekly `cache-warm.yml` refreshes keeps all three architectures' `checksDeps`/`releaseDeps` pinned continuously (~10–20 GiB deduplicated across zstd chunks), while pushing curated `.#cached.<system>` outputs avoids unnecessary `src`/`testSrc` churn. Monitor `/mnt/data/attic` usage on `homelab-2` (~530 GiB free on NVMe) via the existing `/` disk alert.
2. **Hyprland idle detection & privilege split on `nixos`:**
   - `hosts/desktop/configuration.nix` does not currently run `hypridle`, and `garimpo-worker` (confined system user with `ProtectHome=true`) intentionally cannot access `/run/user/1000/hypr/`. If `garimpo-worker` ever expands beyond the strict `00:30–07:00` overnight window into daytime "away from keyboard" idle periods, installing `hypridle` plus a tiny `lorenzo` `systemd.user.services` publisher writing an atomic, timestamped state file (fail-closed when stale) into `/run/garimpo-worker/session-state` is a hard prerequisite before lifting the time-of-day restriction.
3. **Residential upload bandwidth for `macos-latest` Attic pulls:**
   - `lune`'s dual-layer cache (`actions/cache` for heavy static deps + Attic for incremental/tested outputs) already insulates `macos-latest` from pulling multi-GB closures over residential uplink. Keep `actions/cache` intact rather than replacing it with Attic-only on GitHub-hosted ARM/macOS runners.
4. **Escalation threshold for a dedicated Mac mini:**
   - If `lune`'s 12–13m `daemon (macos-latest)` PR wait time remains a recurring workflow bottleneck even after `x86_64-linux` drops to ~1–2m and cold-dep cliffs are eliminated, a dedicated always-on Mac mini M4 on the homelab LAN (not the personal `macbook`) is the clean long-term solution.
