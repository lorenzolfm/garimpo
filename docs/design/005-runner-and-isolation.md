> Historical design note imported from standalone `garimpo` (`37a48d5`). See ADR-003 (#29 / #34) for how this maps into the unified `garimpo` platform.

# Runner and Isolation Design

Records the execution topology, capacity budgets, isolation boundaries, and deployment model for
`garimpo` jobs (addresses issue #4, implemented alongside the `runner` crate in issue #12).

## 1. Machines and Slot Capacity

The homelab is a 3-node bare-metal `kubeadm` cluster:

| Node        | Hardware / Role           | Runs jobs? | Reason                                |
| ----------- | ------------------------- | ---------- | ------------------------------------- |
| `homelab-0` | arm64 RPi 4               | No         | Low CPU/RAM; wrong arch for targets.  |
| `homelab-1` | arm64 RPi 4 (NFS / media) | No         | Low CPU/RAM; media/storage workloads. |
| `ci-server` | amd64 i7 (24 cores, CP)   | Yes        | High CPU/RAM; runs amd64 workloads.   |

`ci-server` also hosts the Kubernetes control plane, `postgres`, `bitcoind`, `lnd`, `elo-fuzz`,
and `despesas-backend`. `garimpo` must never starve those workloads or trigger kernel OOM kills.

### Default Capacity Budget (`ci-server`)

| Resource          | Default Budget  | Per-Job Slot | Notes                                  |
| ----------------- | --------------- | ------------ | -------------------------------------- |
| Concurrent jobs   | 2               | 1            | Hard cap on simultaneous active Jobs.  |
| CPU               | 6 cores (6000m) | 2-3 cores    | Leaves >= 18 cores for CP and Bitcoin. |
| Memory            | 8 GiB (8192Mi)  | 3-4 GiB      | Hard `request == limit` avoids OOMs.   |
| Persistent `/data`| 20 GiB          | Shared PVC   | `hostPath` `/mnt/data/garimpo`, Retain |
| Ephemeral `/tmp`  | 256 MiB / job   | `emptyDir`   | Memory-backed with bounded `sizeLimit` |

All budget parameters (concurrent job slots, total CPU millicores, total memory MiB, per-job
deadline ceiling) are configurable so operators can tune capacity without code changes.

## 2. Control Plane Placement vs. Job Execution

`garimpo` (the control plane) and the jobs it schedules both run on `ci-server`, pinned via:

```yaml
nodeSelector:
  kubernetes.io/hostname: ci-server
```

Although co-located on the same physical machine, they never share a process tree, filesystem
namespace, ServiceAccount, or network policy:

- The `garimpo` Deployment holds a scoped Kubernetes `ServiceAccount` (`garimpo`) with a `Role`
  restricted strictly to `batch/v1` `jobs` (`create`, `get`, `list`, `watch`, `delete`) and core
  `pods` / `pods/log` (`get`, `list`) in its namespace.
- Each run executes in its own short-lived Kubernetes `batch/v1` `Job` Pod with no ServiceAccount
  token mounted and zero network access.
- Both the `garimpo` control plane and its runner Jobs mount the same `ReadWriteOnce` PVC
  (`garimpo-data` -> `/mnt/data/garimpo`, `type: Directory`, owned by `65532:65532`), which works
  cleanly because both Pods are pinned to `ci-server`.

A Kubernetes batch worker can run as a different UID from the Job. For example, the Nix daemon
on `ci-server` accepts worker UID 1001 and the Job runs as 65532. Use a volume that supports POSIX
ACLs and maps the same numeric IDs in both pods. Give the worker and Job access to the batch
directory and its descendants. For a new directory owned by the worker, install the ACL before
either pod creates subdirectories.

```sh
install -d -o 1001 -g 1001 -m 700 /mnt/data/garimpo-batch
setfacl -m u:65532:rwx,d:u:1001:rwx,d:u:65532:rwx,d:g::---,d:o::--- /mnt/data/garimpo-batch
```

The worker creates the run directories and passes its effective UID to the
[entrypoint](006-job-entrypoint.md). A private source file can mask inherited ACL entries
when copied. The Job therefore grants the worker read access to each crash and mutation
result before publishing it. Keep the worker credentials outside this volume.

The `runner::Runner` trait (`submit`, `poll`, `cancel`, `read_logs`) isolates the control plane from
the execution backend. If additional amd64 nodes join the cluster later, scheduling across nodes is
a runner configuration change rather than a domain or scheduler rewrite.

## 3. Run Isolation Model

### Chosen Mechanism: Hardened Kubernetes `batch/v1` Jobs

Alternatives considered:

- **Plain subprocesses inside the `garimpo` container:** Rejected for production. A fuzz or
  mutation target runs untrusted or crash-prone code; sharing the control-plane PID/mount/network
  namespace risks exposing database credentials, cipher keys, or the K8s API token.
- **Host `systemd` units:** Rejected. The homelab runs bare-metal `kubeadm` Kubernetes rather than
  NixOS host units, and driving host `systemd` from a Pod would require privileged host access.
- **NixOS microVMs:** Rejected for now. Adds nested virtualization and host-level lifecycle
  machinery that does not exist in this cluster, with little benefit once containers are
  non-root, read-only, capability-less, seccomp-confined, and network-isolated.
- **Kubernetes `batch/v1` Jobs (Chosen):** Directly matches the proven `apps/elo-fuzz/app.yaml`
  pattern in `lorenzolfm/homelab`. Containerd, cgroups v2, seccomp, and Calico NetworkPolicies are
  already operated and monitored in the cluster.

### Mandatory Job Pod Security Invariants

Every generated `batch/v1` `Job` enforces the following invariants (verified by unit tests in
`runner::k8s_manifest`):

1. **Non-root identity:** `runAsNonRoot: true`, `runAsUser: 65532`, `runAsGroup: 65532` at both
   Pod and Container levels.
2. **Read-only root filesystem:** `readOnlyRootFilesystem: true`. Writable paths are restricted to
   the `/data` PVC mount and a memory-backed `emptyDir` mounted at `/tmp` with a bounded
   `sizeLimit`.
3. **No privilege escalation or capabilities:** `allowPrivilegeEscalation: false`,
   `capabilities.drop: ["ALL"]`, `seccompProfile.type: RuntimeDefault`.
4. **No Kubernetes API credentials or service links:** `automountServiceAccountToken: false` and
   `enableServiceLinks: false` (prevents injecting cluster service host/port env vars into job
   Pods).
5. **Bounded execution and zero retries:** `backoffLimit: 0`, `restartPolicy: Never`,
   `activeDeadlineSeconds` set from the run's configured deadline, and `ttlSecondsAfterFinished`
   for automatic Job/Pod garbage collection.
   A Job whose `FailureTarget` or `Failed` condition has reason `DeadlineExceeded` is reported as
   timed out once its Pod stops terminating. A failed Pod without a Job condition yet waits for
   the Job's verdict, so a deadline kill is never reported as a generic `JobFailed`.
6. **Hard resource boundaries:** Both `resources.requests` and `resources.limits` set for `cpu` and
   `memory`, with `requests.memory == limits.memory` so a memory bug hits the container cgroup
   limit cleanly instead of jeopardizing `bitcoind` or `lnd`.
7. **Private images through named pull secrets:** `imagePullSecrets` lists each
   `--batch-image-pull-secret` given to the worker (none by default). The Secret must exist in the
   jobs namespace. Without it a private image such as `garimpo-fuzz` never pulls.
   A Pod that Kubernetes reports as unable to start (`ImagePullBackOff`, `InvalidImageName`,
   `Unschedulable`) has 120 seconds to recover, the startup allowance inside
   `activeDeadlineSeconds`. The worker then deletes the Job and reports it as failed, with the
   Kubernetes reason in the job's log and summary. If Kubernetes stops reporting a block, a later
   one gets a fresh 120 seconds. A Job whose deadline passes before any container ran also fails
   as never started, not as timed out.
8. **Deterministic labels:** `app: garimpo-job`, `app.kubernetes.io/managed-by: garimpo`,
   `garimpo.io/run-id`, `garimpo.io/project`, `garimpo.io/target`, and `garimpo.io/kind` on both
   Job metadata and Pod template metadata.

### Zero-Egress Network Isolation (Calico)

Runner Pods require zero network access: the kubelet pulls container images on the host, and jobs
read inputs and write corpora, crash artifacts, and logs strictly through `/data` and stdout/stderr.

- A Calico `NetworkPolicy` selects runner Pods (`app.kubernetes.io/managed-by: garimpo`) with
  `policyTypes: [Ingress, Egress]` and empty `ingress`/`egress` lists, denying all inbound and
  outbound traffic (including DNS).
- Because Kubernetes `NetworkPolicy` rules are additive, if `garimpo` jobs run in the `default`
  namespace, `infra/namespaces/netpol-default.yaml`'s `allow-dns-egress` selector MUST exclude
  `app: garimpo-job` (following the exact `elo-fuzz` precedent in `lorenzolfm/homelab`).

### Workstations: Rootless Podman in Its Own Unit

`services.garimpo-worker.batch` of the NixOS module runs batch jobs with the `podman` backend:

- **`kubernetes`** needs a cluster, and a workstation has none.
- **`local`** has no isolation: a run would be a child of the worker, with its files, its credential
  and its network.
- **`podman`** has the same isolation as a Job Pod, needs no root, and starts from the same images.

Podman doesn't run inside the worker's unit, because it needs setuid `newuidmap` and the worker has
`NoNewPrivileges`. It runs in `garimpo-batch.service`, and the worker talks to it over a socket that
only the worker's user can open. These layers confine a run:

| What a run must not reach | What stops it |
| --- | --- |
| Home folders | `ProtectHome` on the unit, so not even Podman sees them |
| The worker's credential and token | The unit hides the worker's state directory and `/run/secrets` |
| The network | `--network=none`, and `PrivateNetwork` on the unit: Podman itself has none |
| The registry credential | Only `garimpo-batch-images.service` loads it, as its own user |
| The Nix daemon | The unit hides its sockets |
| Other projects' corpora and reports | A run mounts only its own report directory (fuzzing: also its corpus and crashes) |
| The owner's CPU and memory | Idle CPU and IO priority, `--memory`, and the limits of `garimpo-worker.slice` |

The container has a read-only root, no capabilities, `no-new-privileges`, Podman's default seccomp
filter, and its own process, IPC and user namespaces. It runs as user 65532, which maps to the
worker's user. `/tmp` is a memory-backed mount that counts against the run's memory. When the worker stops,
systemd stops the unit and every container in it.

When a run needs more than its `memory_mib`, the kernel stops it at that limit, before the owner
notices. A fuzz run ends. In a mutation run only the largest process dies, because some mutants
allocate without end: one in elo took 51 GiB in a minute on a run without a limit. `cargo-mutants`
counts that mutant as caught and goes on. If the run itself dies, it fails and says that it needed
more memory.

What this doesn't stop: a run that escapes from its container is the worker's user inside the unit.
It could then use the unit's socket and read the other runs' data and images, but not the network,
the homes or the worker's files. The owner's kernel is shared, as with every container.

**Images.** `garimpo-batch-images.service` runs when the worker starts and then every hour. It asks
the registry for the digest of each image in `batch.images`, and downloads and loads the changed ones.
Podman then copies the image once for the run's user, which takes seconds and as much disk as the
image. The credential is a containers `auth.json` in `batch.registryAuthFile`, loaded by systemd for that
unit alone. A run starts with `--pull=never`, so it uses what is there. If the image is missing, the
run fails and says so.

The check `nixosWorkstationBatch` runs the real worker against a private registry and tests this
table.

## 4. Deployment Model

`garimpo` is **not** deployed as a NixOS module. The homelab runs `kubeadm` Kubernetes managed
through ArgoCD GitOps in `lorenzolfm/homelab`:

1. **Reproducible OCI builds (`flake.nix`):** `garimpo` publishes minimal non-root (`65532:65532`)
   OCI images `ghcr.io/lorenzolfm/garimpo` (Rust backend) and `ghcr.io/lorenzolfm/garimpo-web`
   (SvelteKit BFF) built with Nix.
2. **ArgoCD GitOps manifests:** Deployed as two hardened Kubernetes Deployments (`garimpo` and
   `garimpo-web`) with `strategy: Recreate` (for `ReadWriteOnce` PVC attachment), `/healthz` and
   `/readyz` HTTP probes, per-app Calico `NetworkPolicy` manifests, Bitnami `SealedSecret` for
   runtime secrets, shared `postgres:5432` database in `default`, and Tailscale Ingress for private
   operator access.
3. **Node storage bootstrap:** `/mnt/data/garimpo` on `ci-server` is provisioned with
   `install -d -o 65532 -g 65532 -m 700 /mnt/data/garimpo` so the `hostPath` (`type: Directory`)
   PersistentVolume never falls back to a root-owned directory.

## 5. Local Development Runner

To test end-to-end scheduling, cancellation, deadline enforcement, and log streaming locally
without a Kubernetes cluster, the `runner` crate also ships `runner::local::LocalRunner`:

- Spawns each run via `tokio::process::Command` in an isolated per-run directory tree
  (`<base_dir>/<job_handle>/{work,tmp,data}`) with `env_clear()`, explicit `TMPDIR`/`HOME`,
  `GARIMPO_*` metadata variables, and `stdin` closed.
- Redirects stdout and stderr to `<base_dir>/<job_handle>/run.log` for incremental offset-based
  reads via `Runner::read_logs`.
- Enforces `deadline_seconds`, bounded concurrent slots, and clean kill-and-reap cancellation.
- **Not for production use:** `LocalRunner` provides directory/env hygiene only, not container,
  process-group, seccomp, cgroup, or network isolation (cancellation kills the direct child
  process only).
