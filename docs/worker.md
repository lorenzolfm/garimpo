# `garimpo-worker`

`garimpo-worker` is the pull-based worker agent that pairs with `garimpo`, leases jobs, checks out commits over HTTPS with `git`, and runs the configured command (by default `nix flake check -L`).

## Binary cache uploads

Garimpo hosts and signs its own Nix binary cache. Set `CACHE_DIR` on the server to enable
storage. Set `CACHE_SOCKET` if you also want to serve the cache over HTTP.

In [projects.toml](gitops-runbook.md#field-reference), set `cache` under `[defaults]` or
for an individual project. Use `cache = ""` under `[[projects]]` to opt out of an inherited
cache.

Garimpo authorizes the worker to attempt an upload by setting `cache_push_name` in the
job lease. Only pushes to an enabled project's default branch qualify. Pull requests
(even from trusted authors), tags, other branches, and batch jobs receive no upload target.
Local runs have no lease and skip uploads.

The worker checks the lease against the job, run, project, and ref. The upload target must
match the project's configured cache. Once Garimpo accepts the job as successful, the
worker looks for Nix outputs. If it finds any, it queries Garimpo for missing paths in
their closure and streams those paths over its existing gRPC connection.
Garimpo [checks access on each request](security-policy.md#garimpo-cache-uploads).
The worker needs no separate cache token or endpoint. An upload failure appears in the
worker log and leaves the job successful.

Before upgrading from Attic, remove the branch allowlist from `[nix]` in `ci.toml` and any
inline CI overrides in `config_override_toml`. The worker rejects unknown fields. Remove
the entire Attic option group under `services.garimpo-worker` before evaluating the updated
NixOS or nix-darwin module.

## Container image (`.#workerImage`)

The Linux OCI image (`packages.<system>.workerImage`, built in `nix/worker-image.nix`) is designed to run over a host- or daemon-mounted `/nix/store` with a read-only root filesystem.

### Design

Every file shipped by the image lives outside `/nix/store` (`includeStorePaths = false`), so bind-mounting a shared `/nix/store` over `/nix/store` never hides the worker or its dependencies:

- `/usr/bin/garimpo-worker` — statically linked musl binary (`<arch>-unknown-linux-musl`, `-C target-feature=+crt-static`), default `Entrypoint`.
- `/usr/bin/git` and `/usr/libexec/git-core/git-remote-http` (plus relative symlinks `git-remote-https -> git-remote-http` and `git-upload-pack -> ../../bin/git`) — statically linked musl `git` built with `RUNTIME_PREFIX=YesPlease` against static `curlMinimal` + OpenSSL, so `git` resolves `libexec/git-core` and `share/git-core/templates` relative to `/usr/bin/git` with no `/nix/store` references.
- `/etc/ssl/certs/ca-bundle.crt` (regular file, plus symlink `ca-certificates.crt -> ca-bundle.crt`) — Mozilla CA bundle copied into the image rather than symlinked into `/nix/store`.
- `/etc/nix/nix.conf` — regular file setting `experimental-features = nix-command flakes`, because `garimpo-worker` clears child job environments (`ScrubbedEnv`) and does not forward `NIX_CONFIG`.
- Default `User`: `65532:65532` (non-root). Deployments override this when the Nix daemon's `allowed-users` requires a specific UID (such as `1001` on `homelab-2`).
- Default `Env`:
  - `HOME=/var/lib/garimpo-worker`
  - `PATH=/nix/var/nix/profiles/default/bin:/usr/bin:/bin`
  - `SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt`
  - `NIX_SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt`
  - `GIT_SSL_CAINFO=/etc/ssl/certs/ca-bundle.crt`
  - `RUST_LOG=info`
  - `SERVICE_VERSION=<git rev>`

The `nix` client binary itself is not baked into the image; it comes from the shared Nix daemon's `/nix/var/nix/profiles/default/bin` mounted alongside `/nix/store` (read-only), matching the daemon's Nix protocol version.

`checks.<system>.workerImage` enforces an exact allowlist of image files and required directories (including `/tmp` mode `1777`), verifies that all shipped binaries are valid statically linked ELF executables (no `PT_INTERP` or `DT_NEEDED`), checks that zero `/nix/store/...` entries or absolute/escaping symlinks exist, verifies that `garimpo-worker` probes `nix --version` with a UID-owned `HOME` even when `HOME` is unset, smoke-tests relocated `git` fetch/checkout and `git-remote-https` dispatch, and negatively tests that injecting `/nix/store/...` paths, extra binaries, non-ELF scripts, or absolute/escaping symlinks fails verification.

## Kubernetes pod shape (`homelab-2`)

Example Deployment for `lorenzolfm/homelab#562` running over the shared `github-runner-nix-daemon` store on `homelab-2`.

Prerequisites on `homelab-2`:

- Pre-create the persistent state directory owned by UID/GID `1001` (`runner`) so restarts keep the paired worker credential (`0600`):
  ```bash
  sudo install -d -o 1001 -g 1001 -m 700 /mnt/data/garimpo-worker
  ```
- Seal a pairing token into Secret `garimpo-worker-pairing` (key `pairing-token`). For private repositories without per-job clone tokens, pass `--github-token-file /secrets/github-token` as well.
- Ensure `netpol.yaml` denies all ingress and allows egress only to DNS, `garimpo:50051`,
  and public `:443` (GitHub and `cache.nixos.org`).

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: garimpo-worker
  namespace: default
  labels:
    app: garimpo-worker
  annotations:
    ignore-check.kube-linter.io/no-readiness-probe: "outbound gRPC poller with no listening port"
    ignore-check.kube-linter.io/no-liveness-probe: "a probe restart would abandon an in-flight CI job"
    probe-exempt.homelab/no-readiness-probe: "worker"
    probe-exempt.homelab/no-liveness-probe: "worker"
spec:
  replicas: 1
  strategy:
    type: Recreate
  selector:
    matchLabels:
      app: garimpo-worker
  template:
    metadata:
      labels:
        app: garimpo-worker
    spec:
      nodeSelector:
        kubernetes.io/hostname: homelab-2
      priorityClassName: ci-runner-low
      automountServiceAccountToken: false
      enableServiceLinks: false
      imagePullSecrets:
        - name: ghcr-pull
      terminationGracePeriodSeconds: 60
      # Override the image default (65532:65532) to 1001 (runner) because
      # github-runner-nix-daemon sets `allowed-users = root runner`.
      securityContext:
        runAsNonRoot: true
        runAsUser: 1001
        runAsGroup: 1001
        fsGroup: 1001
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: garimpo-worker
          # Pin both tag and digest once published (#24).
          image: ghcr.io/lorenzolfm/garimpo-worker:sha-REPLACE_ME@sha256:REPLACE_ME
          args:
            - run
            - --server
            - http://garimpo:50051
            - --name
            - homelab-2
            - --state-dir
            - /var/lib/garimpo-worker
            - --token-file
            - /secrets/pairing-token
            - --max-concurrency
            - "2"
            - --label
            - homelab-2
          securityContext:
            runAsNonRoot: true
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: ["ALL"]
          env:
            # Reuse github-runner-nix-daemon's warm store. Because the daemon
            # runs with `sandbox = false`, the trust boundary is garimpo's
            # webhook gate (trusted senders only, no fork heads).
            - name: NIX_REMOTE
              value: daemon
          resources:
            requests:
              cpu: 250m
              memory: 512Mi
              ephemeral-storage: 1Gi
            limits:
              cpu: "6"
              memory: 4Gi
              ephemeral-storage: 16Gi
          volumeMounts:
            - name: pairing
              mountPath: /secrets
              readOnly: true
            - name: state
              mountPath: /var/lib/garimpo-worker
            - name: tmp
              mountPath: /tmp
            - name: nix
              mountPath: /nix/store
              subPath: store
              readOnly: true
            - name: nix
              mountPath: /nix/var/nix/profiles
              subPath: var/nix/profiles
              readOnly: true
            - name: nix
              mountPath: /nix/var/nix/daemon-socket
              subPath: var/nix/daemon-socket
      volumes:
        - name: pairing
          secret:
            secretName: garimpo-worker-pairing
            defaultMode: 0440
        - name: state
          hostPath:
            path: /mnt/data/garimpo-worker
            type: Directory
        - name: tmp
          emptyDir:
            medium: Memory
            sizeLimit: 64Mi
        - name: nix
          persistentVolumeClaim:
            claimName: github-runner-nix
```

## Verifying the image locally against a host Nix daemon

Build and load the image:

```bash
nix build --no-update-lock-file .#workerImage
docker load < result
```

Verify that `garimpo-worker` and `git ls-remote` work over an empty `/nix/store` with a read-only root filesystem:

```bash
empty_store="$(mktemp -d)"
docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  -v "$empty_store:/nix/store:ro" \
  garimpo-worker:local --version

# For private repos (lorenzolfm/garimpo), pass a token via GIT_CONFIG_* just as garimpo-worker does:
basic="$(printf 'x-access-token:%s' "$(gh auth token)" | base64 -w0)"
docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  -e GIT_TERMINAL_PROMPT=0 \
  -e GIT_CONFIG_COUNT=1 \
  -e GIT_CONFIG_KEY_0="http.https://github.com/.extraheader" \
  -e "GIT_CONFIG_VALUE_0=AUTHORIZATION: basic $basic" \
  -v "$empty_store:/nix/store:ro" \
  --entrypoint /usr/bin/git \
  garimpo-worker:local ls-remote https://github.com/lorenzolfm/garimpo HEAD
rm -rf "$empty_store"
```

Verify `git` checkout + `nix flake check` through the host Nix daemon (matching the homelab-2 mount layout):

```bash
nix_pkg="$(dirname "$(dirname "$(readlink -f "$(command -v nix)")")")"
work="$(mktemp -d)"
mkdir -p "$work/profiles" "$work/home" "$work/cache" "$work/tmp"
ln -s "$nix_pkg" "$work/profiles/default"

sha="$(git rev-parse origin/main)"
basic="$(printf 'x-access-token:%s' "$(gh auth token)" | base64 -w0)"

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e HOME=/var/lib/garimpo-worker/home \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -e GIT_TERMINAL_PROMPT=0 \
  -v /nix/store:/nix/store:ro \
  -v "$work:/var/lib/garimpo-worker:rw" \
  --entrypoint /usr/bin/git \
  garimpo-worker:local init --quiet /var/lib/garimpo-worker/src

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e HOME=/var/lib/garimpo-worker/home \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -e GIT_TERMINAL_PROMPT=0 \
  -e GIT_CONFIG_COUNT=1 \
  -e GIT_CONFIG_KEY_0="http.https://github.com/.extraheader" \
  -e "GIT_CONFIG_VALUE_0=AUTHORIZATION: basic $basic" \
  -v /nix/store:/nix/store:ro \
  -v "$work:/var/lib/garimpo-worker:rw" \
  -w /var/lib/garimpo-worker/src \
  --entrypoint /usr/bin/git \
  garimpo-worker:local fetch --no-tags --quiet https://github.com/lorenzolfm/garimpo.git "$sha"

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e HOME=/var/lib/garimpo-worker/home \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -e GIT_TERMINAL_PROMPT=0 \
  -v /nix/store:/nix/store:ro \
  -v "$work:/var/lib/garimpo-worker:rw" \
  -w /var/lib/garimpo-worker/src \
  --entrypoint /usr/bin/git \
  garimpo-worker:local checkout --quiet --detach "$sha"

docker run --rm --read-only --cap-drop=ALL --security-opt=no-new-privileges \
  --user "$(id -u):$(id -g)" \
  -e NIX_REMOTE=daemon \
  -e HOME=/var/lib/garimpo-worker/home \
  -e XDG_CACHE_HOME=/var/lib/garimpo-worker/cache \
  -e TMPDIR=/var/lib/garimpo-worker/tmp \
  -v /nix/store:/nix/store:ro \
  -v "$work/profiles:/nix/var/nix/profiles:ro" \
  -v /nix/var/nix/daemon-socket:/nix/var/nix/daemon-socket:rw \
  -v "$work:/var/lib/garimpo-worker:rw" \
  -w /var/lib/garimpo-worker/src \
  --entrypoint /nix/var/nix/profiles/default/bin/nix \
  garimpo-worker:local flake check

chmod -R u+w "$work" && rm -rf "$work"
```

Note: Nix requires `$HOME` to be owned by the container's effective UID when `/etc/passwd` has no matching entry. `garimpo-worker` creates each job's `HOME` and `TMPDIR` inside `--state-dir` under its own UID automatically.

## NixOS and macOS hosts

Non-containerized machines use `nixosModules.garimpo-worker` (`nix/modules/nixos-worker.nix`) or `darwinModules.garimpo-worker` (`nix/modules/darwin-worker.nix`), which wire `pkgs.git`, Nix, cgroup/launchd QoS, and optional availability gates directly.
