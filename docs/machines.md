# Machine Onboarding

Add a NixOS or macOS (`nix-darwin`) machine to the `garimpo` fleet by minting a
one-time pairing token and enabling `services.garimpo-worker` with a role preset.

## Presets

`services.garimpo-worker.preset` applies overridable `lib.mkDefault` values:

| Option | `preset = "dedicated"` | `preset = "workstation"` |
| --- | --- | --- |
| `maxConcurrency` | `2` | `1` |
| `availabilityGate.enable` | `false` | `true` |
| `availabilityGate.maxRootDiskPercent` | unchanged | `85` (stops running job) |
| `availabilityGate.leaseMaxRootDiskPercent` | unchanged | `80` (refuses new leases) |
| `nixGc` (`min-free` / `max-free`) | `16 GiB` / `48 GiB`, GC at `75%` -> `70%` | `16 GiB` / `48 GiB`, GC at `75%` -> `70%` |
| NixOS CPU/IO priority | `CPUWeight = 100`, `IOWeight = 100`, `Nice = 0` | `CPUWeight = 10`, `IOWeight = 10`, `Nice = 10`, `other` / `best-effort` |
| NixOS `schedule.enable` | `false` | `false` (retries via availability gate timer) |
| macOS `mode` | `"daemon"` (`launchd.daemons`) | `"agent"` (`launchd.user.agents`) |
| macOS `alwaysOn` | `true` (`caffeinate -s -i`) | `false` |
| macOS `caffeinatePerJob` | `false` | `true` |
| macOS QoS & Nix caps | `Standard`, `Nice = 0`, uncapped Nix | `Background`, `Nice = 19`, `LowPriorityIO`, `nixCores = 4`, `nixMaxJobs = 1` |
| macOS gate defaults | full wake | full wake, AC, 10m idle, 80% lease / 85% stop disk |
| With `ownerBudgets.away` | not needed | `CPUWeight = 10`, own Nix daemon, no disk or idle gate |

Leave `preset = null` (the default) to keep every option at its plain module default.
Any option set by a preset can be overridden directly in your host config.

## 1. Mint a Pairing Token

Pairing tokens are single-use, expire in at most 24 hours (`--ttl <= 24h`), and are
bound to `--machine <name>`. `<name>` must be lowercase alphanumeric words joined by `-`
(at most 64 bytes) and must match `services.garimpo-worker.name` (which defaults to
`networking.hostName` — set `name` explicitly if your hostname uses uppercase letters or
dots):

```sh
garimpo admin pairing-token create --machine <machine-name> --ttl 24h
```

Against the homelab Kubernetes deployment:

```sh
kubectl exec deploy/garimpo -c garimpo -- \
  /proc/1/exe admin pairing-token create --machine <machine-name> --ttl 24h
```

Store the token outside `/nix/store` (for example via `sops-nix`, `agenix`, or a
`0600` file such as `/etc/garimpo-worker/token`). On NixOS, systemd `LoadCredential`
reads `tokenFile` as root so `0600 root:root` works; on macOS the launcher reads
`tokenFile` directly as the worker user. On first start the worker redeems the token
and persists its credential in `<stateDir>/credential` (`0600`).

Use the plain `http://` gRPC endpoint over Tailscale (for example
`http://garimpo.tail174781.ts.net:50051`); `garimpo-worker` currently rejects `https://`.

## 2. NixOS (`nixosModules.garimpo-worker`)

Add `garimpo` as a flake input and import `garimpo.nixosModules.garimpo-worker`.

### Dedicated build/fuzz host

```nix
services.garimpo-worker = {
  enable = true;
  preset = "dedicated";
  serverUrl = "http://garimpo.tail174781.ts.net:50051";
  tokenFile = config.sops.secrets.garimpo-worker-token.path;
};
```

### Daily-driver workstation

```nix
services.garimpo-worker = {
  enable = true;
  preset = "workstation";
  serverUrl = "http://garimpo.tail174781.ts.net:50051";
  tokenFile = config.sops.secrets.garimpo-worker-token.path;
};
```

`preset = "workstation"` enables `availabilityGate.enable = true`. The worker stays
connected and heartbeats its `gated` state and reason when a check vetoes (instead of
appearing `online` or silently failing to start). Disk gating uses two ceilings with
5 percentage points of headroom: `leaseMaxRootDiskPercent` (default `80%`, or
`maxRootDiskPercent - 5`) refuses new leases, and `maxRootDiskPercent` (default `85%`)
stops a running job. To keep the Nix store bounded without removing profiles or GC roots,
`nixGc` configures `nix.settings.min-free` (`16 GiB`) and `max-free` (`48 GiB`) and runs
`nix-store --gc --max-freed` when disk usage hits `75%` down to `70%`.

#### Work beside the owner

By default a workstation is on or off. With `ownerBudgets` it takes less work while its owner uses
it, and sheds one job at a time under pressure
([how it works](design/008-placement.md#step-4-532--implemented-workstations)):

```nix
services.garimpo-worker = {
  enable = true;
  preset = "workstation";
  serverUrl = "http://garimpo.tail174781.ts.net:50051";
  tokenFile = config.sops.secrets.garimpo-worker-token.path;
  owner = "alice";
  ownerBudgets = {
    away = { cores = 24; memoryMiB = 40960; maxJobs = 6; };
    present = { cores = 8; memoryMiB = 12288; maxJobs = 2; };
  };
  availabilityGate = {
    conflictUnits = [ "borgmatic.service" ];
    vetoProcesses.exact = [ "obs" ];
  };
};
```

- Leave out `present` to take no jobs while the owner is there.
- `pressure.<signal> = { hold = …; shed = …; }` changes a limit.
- Builds go through `garimpo-nix-daemon.service`, at low priority and inside `resources.memoryMax`.
- The compositor must tell logind when the session is idle. GNOME does. For Hyprland or Sway, run
  `swayidle -w idlehint 600`. Without it, the owner always counts as present.
- `garimpo-worker-ctl pause [2h]`, `resume` and `status` work without `sudo` for `owner`.

#### Mutation runs on a workstation

A workstation with `ownerBudgets` can also take mutation and fuzz runs, in rootless Podman without
network ([how it works](design/008-placement.md#step-5-533--implemented-mutation-runs-on-the-desktop)):

```nix
services.garimpo-worker.batch = {
  enable = true;
  images = [
    "ghcr.io/lorenzolfm/garimpo-mutants:main"
    "ghcr.io/lorenzolfm/elo-mutants:main"
  ];
  registryAuthFile = config.sops.secrets.garimpo-registry-auth.path;
};
```

1. Make a GitHub token that can only read packages. Put it in an `auth.json` for `ghcr.io`
   (`skopeo login --authfile auth.json ghcr.io` writes one) and store that file as the secret
   `garimpo-registry-auth`. Public images need no `registryAuthFile`.
2. Rebuild, then check the images with `systemctl status garimpo-batch-images`. They are looked up
   when the worker starts and every hour (`imagesCalendar`).
3. On **Schedule**, make a schedule whose capacity unit is the **name of the worker**, for example
   `desktop`. Its runs wait for that machine only. If it is off, paused or vetoed during the whole
   slot, the schedule says so.

A run needs its target's `cpu_millicores` and `memory_mib` free in the budget that applies, so pick an
hour when you are away, or make the present budget large enough. Images and reports are in
`/var/lib/garimpo-batch` (`batch.stateDir`), and reports are deleted after 14 days. `batch.enable`
replaces `rootlessPodman.enable`, and the two can't be on together. macOS has no batch lane.

Optional workstation overrides: `schedule.enable = true` (off-hours timer with systemd
`ExecCondition`), `availabilityGate.nvidia.enable = true`, `rootlessPodman.enable = true`,
or `availabilityGate.vetoProcesses`.

Rebuild with `sudo nixos-rebuild switch` and confirm the host appears on `/machines`.

### Cgroups for Nix builds

With `enableNix` (the default), the module turns on `nix.settings.use-cgroups`, so each Nix
build runs in its own cgroup. The worker then reads the build's exact peak memory and CPU time
from the kernel, which garimpo uses to size jobs. Without it, the worker samples the build's
processes, and peak memory can be 5-10% off.

`nix-daemon` refuses to start with `use-cgroups` unless the `cgroups` experimental feature is on.
Nix has had the feature since 2.12, and it is still experimental in 2.36. The module adds
`extra-experimental-features = cgroups` as the last line of `nix.extraOptions`, which keeps the
features the host already sets in `nix.settings` or `nix.extraOptions`.

To opt out, set `nix.settings.use-cgroups = false`. The feature stays on, but does nothing alone.
`use-cgroups` is on by default only while the module's line is the last one, because a later
`experimental-features` line would drop the feature. If the host replaces `nix.extraOptions` with
`lib.mkForce` or adds lines after the module's, `use-cgroups` stays off by default. The macOS module
sets neither, because macOS has no cgroups.

## 3. macOS (`darwinModules.garimpo-worker`)

Add `garimpo` as a flake input and import `garimpo.darwinModules.garimpo-worker`.

At boot, `launchd` can start the job before macOS mounts the Nix volume. In both daemon and agent
mode, `launchd` starts `/bin/sh` from the system volume. The shell runs `/bin/wait4path /nix/store`,
then uses `exec` to replace itself with the launcher. The worker keeps the same PID so it receives
`SIGTERM` from `launchd` and can drain running jobs.

Every macOS worker checks for full wake before requesting a lease. During Dark Wake, a sleep
transition or a failed power check, the worker reports a power veto and waits for a fresh reading.
A long HID idle time alone cannot open the gate. With no gate command, the worker checks again
every 15 seconds. With a gate command, its polling interval and hysteresis apply.

`availabilityGate.requireFullWake` also checks wake state in the standalone gate used by
`garimpo-worker-ctl`. Turning it off leaves the worker’s own lease check in place. A wake veto
blocks new leases. Other gate checks, such as battery power, can still stop running jobs.

### Dedicated MacBook or Mac mini

`preset = "dedicated"` defaults to `mode = "daemon"` and `alwaysOn = true`. Set
`user` to the non-root macOS user that owns the worker process and can read
`tokenFile`:

```nix
services.garimpo-worker = {
  enable = true;
  preset = "dedicated";
  user = "lorenzo";
  serverUrl = "http://garimpo.tail174781.ts.net:50051";
  tokenFile = "/etc/garimpo-worker/token";
};
```

### Daily-driver MacBook

`preset = "workstation"` defaults to `mode = "agent"` with AC power, 10-minute HID
idle, 80% lease / 85% stop disk gates, and automatic Nix store GC (`75%` -> `70%`, plus
`min-free = 16 GiB` / `max-free = 48 GiB`) enabled (ensure `tokenFile` is readable by
the logged-in user):

```nix
services.garimpo-worker = {
  enable = true;
  preset = "workstation";
  serverUrl = "http://garimpo.tail174781.ts.net:50051";
  tokenFile = "/etc/garimpo-worker/token";
};
```

`ownerBudgets`, `pressure`, `owner` and `garimpo-worker-ctl` work as on NixOS. With owner budgets,
the gate keeps the AC power and full wake checks. Builds go through a second `nix-daemon` that
launchd runs at background priority. macOS can't cap the memory of builds, so keep the budgets well
below the Mac's memory.

### Off-cluster workstation options

Workstations running outside the Kubernetes cluster can configure Nix build caps, an external
binary cache origin, fail-closed gRPC socket binding, and per-job sleep inhibition declaratively
without patching `garimpo-worker`:

```nix
services.garimpo-worker = {
  enable = true;
  preset = "workstation";
  serverUrl = "http://garimpo.tail174781.ts.net:50051";
  cacheUrl = "https://cache.tail174781.ts.net";
  tokenFile = "/etc/garimpo-worker/token";
  caffeinatePerJob = true;
  resources = {
    nixCores = 4;
    nixMaxJobs = 1;
  };
};
```

- **Nix build limits (`resources.nixCores`, `resources.nixMaxJobs`)**: Passed as `--nix-cores` and
  `--nix-max-jobs` (and read from `GARIMPO_WORKER_NIX_CORES` / `GARIMPO_WORKER_NIX_MAX_JOBS`).
  `garimpo-worker` injects `cores` and `max-jobs` into each non-deploy job's `NIX_CONFIG` whether
  or not a binary cache is leased, without forwarding the host's `NIX_CONFIG`. `nixCores` acts as
  an upper bound: server-assigned `assigned_cores` can lower `cores` for both `NIX_CONFIG` and
  `nix build --cores`, never raise it.
- **External binary cache origin (`cacheUrl`)**: Passed as `--cache-url` (or
  `GARIMPO_WORKER_CACHE_URL`). Must be an `http://` or `https://` origin without credentials, path,
  query, or fragment. Rewrites the scheme and authority of both leased `cache_substituter.url` and
  served machine cache URLs while preserving `/cache/<name>`, `/machines/<machine>`, trusted public
  keys, and `require-sigs = true`. If the worker's user isn't in the daemon's `trusted-users`,
  use the same origin for the `url` of each entry in `caches`.
- **Fail-closed bound gRPC (`bindInterface`, `bindAddress`)**: Passed as `--bind-interface` and
  `--bind-address` (or at runtime via `GARIMPO_WORKER_BIND_INTERFACE` and
  `GARIMPO_WORKER_BIND_ADDRESS`, so wrapper launchers can resolve dynamic tunnel interfaces such as
  `utun4` at start time). Every gRPC connect and reconnect binds outbound sockets via `IP_BOUND_IF`
  (macOS) or `SO_BINDTODEVICE` (Linux) and the configured local IP, failing closed without falling
  back to the default route if the interface or address is unavailable. A variable that is set but
  empty stops the worker at start, so a launcher that finds no tunnel can't connect outside it.
- **Per-job sleep inhibition (`caffeinatePerJob`)** defaults to true on macOS workstations and
  false elsewhere. The worker runs `caffeinate -i -w <worker-pid>` for each job until it reports
  the result. It adds `-s` when `pmset` confirms AC power. The assertion ends if the worker exits.
  Set `caffeinatePerJob = false` to opt out. The separate `alwaysOn` setting is unchanged.

Rebuild with `sudo darwin-rebuild switch` and confirm the host appears on `/machines`.

## Always-On MacBook Checklist

When `services.garimpo-worker.alwaysOn = true` (the default for
`preset = "dedicated"` on macOS), the launcher runs
`/usr/bin/caffeinate -s -i -w <worker-pid>` alongside `garimpo-worker`:

- `-i` prevents idle sleep while the worker is running.
- `-s` prevents system sleep while plugged into AC power.
- `-w <worker-pid>` ties the assertion lifetime directly to `garimpo-worker` so
  `launchd` still delivers `SIGTERM` to the worker for graceful job draining.

For a dedicated MacBook running overnight CI, fuzzing, and mutation slots, apply
these one-time host settings as needed:

1. **Keep the MacBook on AC power** and disable idle AC sleep:

   ```sh
   sudo pmset -c sleep 0
   sudo pmset -c autorestart 1
   ```

2. **Optional closed-lid (clamshell) operation without an external display:**
   `caffeinate -s` keeps the machine awake on AC power, but macOS still sleeps a
   MacBook when the lid closes with no external monitor attached unless
   `disablesleep` is enabled:

   ```sh
   sudo pmset -a disablesleep 1
   ```

   Note that `disablesleep 1` applies on battery as well; revert it before travel
   with `sudo pmset -a disablesleep 0`.

3. **Verify sleep assertions and launchd state:**

   ```sh
   pmset -g assertions
   sudo launchctl print system/org.garimpo.worker
   ```

   Look for `PreventSystemSleep` and `PreventUserIdleSystemSleep` held by
   `caffeinate` while `org.garimpo.worker` is running.
