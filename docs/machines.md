# Machine Onboarding

Add a NixOS or macOS (`nix-darwin`) machine to the `garimpo` fleet by minting a
one-time pairing token and enabling `services.garimpo-worker` with a role preset.

## Presets

`services.garimpo-worker.preset` applies overridable `lib.mkDefault` values:

| Option | `preset = "dedicated"` | `preset = "workstation"` |
| --- | --- | --- |
| `maxConcurrency` | `2` | `1` |
| `availabilityGate.enable` | `false` | `true` |
| `availabilityGate.maxRootDiskPercent` | unchanged | `85` |
| NixOS CPU/IO priority | `CPUWeight = 100`, `IOWeight = 100`, `Nice = 0` | `CPUWeight = 10`, `IOWeight = 10`, `Nice = 19`, `idle` scheduling |
| NixOS `schedule.enable` | `false` | `false` (retries via availability gate timer) |
| macOS `mode` | `"daemon"` (`launchd.daemons`) | `"agent"` (`launchd.user.agents`) |
| macOS `alwaysOn` | `true` (`caffeinate -s -i`) | `false` |
| macOS QoS & Nix caps | `Standard`, `Nice = 0`, uncapped Nix | `Background`, `Nice = 19`, `LowPriorityIO`, `nixCores = 4`, `nixMaxJobs = 1` |
| macOS gate defaults | disabled | AC power (`pmset`), 10m idle (`ioreg`), 85% disk |

Leave `preset = null` (the default) to keep every option at its plain module default.
Any option set by a preset can be overridden directly in your host config.

## 1. Mint a Pairing Token

Pairing tokens are single-use, expire in at most 24 hours (`--ttl <= 24h`), and are
bound to `--machine <name>` (which must match `services.garimpo-worker.name`,
defaulting to `networking.hostName`):

```sh
garimpo admin pairing-token create --machine <machine-name> --ttl 24h
```

Against the homelab Kubernetes deployment:

```sh
kubectl exec deploy/garimpo -c garimpo -- \
  /proc/1/exe admin pairing-token create --machine <machine-name> --ttl 24h
```

Store the token outside `/nix/store` (for example via `sops-nix`, `agenix`, or a
`0600` file such as `/etc/garimpo-worker/token`). On first start the worker redeems
the token and persists its credential in `<stateDir>/credential` (`0600`).

## 2. NixOS (`nixosModules.garimpo-worker`)

Add `garimpo` as a flake input and import `garimpo.nixosModules.garimpo-worker`.

### Dedicated build/fuzz host

```nix
services.garimpo-worker = {
  enable = true;
  preset = "dedicated";
  serverUrl = "https://garimpo.tail174781.ts.net";
  tokenFile = config.sops.secrets.garimpo-worker-token.path;
};
```

### Daily-driver workstation

```nix
services.garimpo-worker = {
  enable = true;
  preset = "workstation";
  serverUrl = "https://garimpo.tail174781.ts.net";
  tokenFile = config.sops.secrets.garimpo-worker-token.path;
};
```

Optional workstation overrides: `schedule.enable = true` (off-hours timer),
`availabilityGate.nvidia.enable = true`, `rootlessPodman.enable = true`, or
`availabilityGate.vetoProcesses`.

Rebuild with `sudo nixos-rebuild switch` and confirm the host appears online on
`/machines`.

## 3. macOS (`darwinModules.garimpo-worker`)

Add `garimpo` as a flake input and import `garimpo.darwinModules.garimpo-worker`.

### Dedicated MacBook or Mac mini

`preset = "dedicated"` defaults to `mode = "daemon"` and `alwaysOn = true`. Set
`user` to the non-root macOS user that owns the worker process and can read
`tokenFile`:

```nix
services.garimpo-worker = {
  enable = true;
  preset = "dedicated";
  user = "lorenzo";
  serverUrl = "https://garimpo.tail174781.ts.net";
  tokenFile = "/etc/garimpo-worker/token";
};
```

### Daily-driver MacBook

`preset = "workstation"` defaults to `mode = "agent"` with AC power, 10-minute HID
idle, and 85% disk gates enabled:

```nix
services.garimpo-worker = {
  enable = true;
  preset = "workstation";
  serverUrl = "https://garimpo.tail174781.ts.net";
  tokenFile = "/etc/garimpo-worker/token";
};
```

Rebuild with `sudo darwin-rebuild switch` and confirm the host appears online on
`/machines`.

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
