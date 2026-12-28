# GitOps Runbook: Projects and Machine Enrollment

Every repository garimpo builds and every machine allowed to run jobs is declared in git, never clicked together in the web UI.

- **Projects** live in `projects.toml`, mounted into `deploy/garimpo` from a ConfigMap in `lorenzolfm/homelab` (`apps/garimpo/`) and pointed to by `PROJECTS_FILE`.
- **Machines** enroll using one-time, machine-bound pairing tokens minted by the `garimpo` CLI (`garimpo admin pairing-token create`) and stored encrypted in git (`kubeseal` in `lorenzolfm/homelab`, `sops` in `lorenzolfm/nixos`).

The server image is distroless (no shell, no `PATH`), so all CLI commands in Kubernetes invoke PID 1's binary via `/proc/1/exe`:

```bash
kubectl exec deploy/garimpo -c garimpo -- /proc/1/exe <subcommand>
```

---

## 1. Declarative `projects.toml` Layout

`garimpo` reads `PROJECTS_FILE` at boot (failing boot if the file is missing or invalid) and reloads it automatically on change (polling every 5 seconds so Kubernetes ConfigMap symlink swaps are picked up cleanly without restarting the pod).

- Projects in `projects.toml` are upserted with `managed_in_git = true` and shown **read-only** in `/projects` with a **managed in git** badge.
- `github_repo_id` and `installation_id` are both optional in `[[projects]]` (and `installation_id` is optional in `[defaults]`). When omitted, `garimpo` resolves them at load time from the GitHub App installation (`GET /repos/{owner}/{repo}/installation` and `GET /repos/{owner}/{repo}`), logs the resolved IDs, caches them per repository, and refreshes the installation ID automatically on `404`/`401` (for example, after reinstalling the App). Explicit `github_repo_id` or `installation_id` values still override automatic lookup.
- If the GitHub App cannot see a declared repository (not installed or missing access), `garimpo` logs an error naming the repository, continues booting, fails loudly on `/projects` (marking the project **App not installed** / **Repo ID unresolved** and disabling **Run…**), and retries resolution automatically once the App gains access.
- `/projects` also lists every repository visible to the GitHub App that is not yet declared in `projects.toml`, each with its ready-to-paste `[[projects]]` block (config stays in git — `garimpo` never enrolls a repo on its own), and shows per project whether its root flake exposed `checks.x86_64-linux` on the last run.
- Removing a project from `projects.toml` sets `enabled = false` and emits one log line (`disabled project removed from projects.toml`). The project row and all its past runs stay intact and visible in `/runs`.
- Reload errors (syntax error, duplicate slug/repo, invalid field) are logged and ignored without modifying or disabling existing projects.

### ConfigMap and Deployment Wiring (`lorenzolfm/homelab` `apps/garimpo/`)

```yaml
apiVersion: v1
kind: ConfigMap
metadata:
  name: garimpo-projects
  namespace: default
data:
  projects.toml: |
    [defaults]
    default_branch = "main"
    visibility = "private"
    trusted_authors = ["lorenzolfm"]
    allow_forks = false
    default_labels = ["nix"]

    [[projects]]
    slug = "garimpo"
    repo = "lorenzolfm/garimpo"
    default_labels = ["nix"]

    [[projects]]
    slug = "elo"
    repo = "lorenzolfm/elo"
```

Mount it in `deploy/garimpo`:

```yaml
env:
  - name: PROJECTS_FILE
    value: /etc/garimpo/projects.toml
volumeMounts:
  - name: projects-config
    mountPath: /etc/garimpo
    readOnly: true
volumes:
  - name: projects-config
    configMap:
      name: garimpo-projects
```

### Field Reference

To trust a GitHub App, include its full login (for example, `github-actions[bot]`) in both
`GITHUB_TRUSTED_SENDERS` and the project's `trusted_authors`. The login `github-actions` names a
different account. Repository owners still use ordinary GitHub logins.

Before rolling back to a version without App support, remove bot entries from
`GITHUB_TRUSTED_SENDERS` and update all affected projects while the current version is running.
Keep at least one approved ordinary login in each restricted list. Reconcile Git-managed projects
and update API-managed projects. Disabling a project alone leaves its trust list in the database.
The old constraint requires this query to return no rows, including for disabled projects.

```sql
SELECT slug FROM projects
WHERE EXISTS (SELECT FROM unnest(trusted_authors) AS author WHERE author LIKE '%[bot]');
```

| Section | Field | Required | Default | Notes |
| --- | --- | --- | --- | --- |
| `[defaults]` | `installation_id` | No | Auto-resolved | Optional fallback GitHub App installation ID for all projects. When omitted (and not set per project), resolved via `GET /repos/{owner}/{repo}/installation`. |
| `[defaults]` | `default_branch` | No | `"main"` | Fallback branch for CI and config sync. |
| `[defaults]` | `visibility` | No | `"private"` | `"public"` or `"private"` (fail-closed default: `"private"`). |
| `[defaults]` | `mode` | No | `"gate"` | `"gate"` or `"shadow"` (default: `"gate"`). Shadow projects post a `neutral` Check Run immediately, still run and record jobs for comparison, and are leased after gating projects. |
| `[defaults]` | `trusted_authors` | No | — | Non-empty list of GitHub logins trusted to trigger runs. |
| `[defaults]` | `allow_forks` | No | `false` | Fail-closed default: `false`. |
| `[defaults]` | `default_labels` | No | `[]` | Default worker labels required by jobs. |
| `[defaults]` | `before_merge_check` | No | `false` | Default for each project's checklist check. |
| `[defaults]` | `hold_bot_pull_requests` | No | `false` | Default for `hold_bot_pull_requests` of each project. |
| `[defaults]` | `pull_request_priority` | No | `"normal"` | Default for `pull_request_priority` of each project. |
| `[defaults]` | `reuse_pull_request_results` | No | `true` | Default for `reuse_pull_request_results` of each project. |
| `[defaults]` | `cache` | No | — | Default Garimpo binary cache name, e.g. `"main"`. |
| `[[projects]]` | `repo` | **Yes** | — | `"owner/name"` format. |
| `[[projects]]` | `github_repo_id` | No | Auto-resolved | Optional positive numeric GitHub repository ID; resolved from the GitHub App installation and logged when omitted. |
| `[[projects]]` | `slug` | No | Lowercase repo name | Lowercase words joined by `-`, max 64 bytes. |
| `[[projects]]` | `installation_id` | No | `[defaults]` or auto-resolved | Optional positive GitHub App installation ID; overrides `[defaults]` and automatic lookup when set. |
| `[[projects]]` | `trusted_authors` | Unless in `[defaults]` | `[defaults]` | Must be non-empty (fail-closed). |
| `[[projects]]` | `enabled` | No | `true` | Set `false` to disable without removing the block. |
| `[[projects]]` | `visibility` | No | `[defaults]` | `"public"` or `"private"`. |
| `[[projects]]` | `mode` | No | `[defaults]` | `"gate"` or `"shadow"`. Shadow projects never leave a Check Run pending or failing, except for a held run, and yield worker capacity to gating projects. |
| `[[projects]]` | `default_branch` | No | `[defaults]` | Bare name for CI and config sync. |
| `[[projects]]` | `default_labels` | No | `[defaults]` | Unique worker labels (at most 32). |
| `[[projects]]` | `allow_forks` | No | `[defaults]` | Boolean. |
| `[[projects]]` | `before_merge_check` | No | `[defaults]` | Check the [before merge checklist](#before-merge-checklist). |
| `[[projects]]` | `hold_bot_pull_requests` | No | `[defaults]` | Hold runs that a bot starts on a pull request. See [below](#hold-bot-pull-requests). |
| `[[projects]]` | `pull_request_priority` | No | `[defaults]` | `"high"` or `"normal"`. Priority of the pull request runs that people start. See [below](#raise-the-priority-of-pull-requests). |
| `[[projects]]` | `reuse_pull_request_results` | No | `[defaults]` | Let a push to the default branch reuse what its pull request passed. See [below](#reuse-pull-request-results). |
| `[[projects]]` | `cache` | No | `[defaults]` | Cache name or `""` to disable uploads. |
| `[[projects]]` | `cache_push_branches` | No | `[]` | Additional trusted push branches. |
| `[[projects]]` | `config_override_toml` | No | — | Inline project or CI config. |

A named cache enables uploads for pushes to the default branch. To trust additional
branches, set `cache_push_branches = ["release/v1", "release/v2"]` on the project.
Use at most 64 exact Git branch names of up to 244 ASCII letters, digits, or
`.`, `_`, `/` and `-` characters. This setting does not create push triggers.
Grant this only to branches protected as strictly as the default branch.
Pull requests and tags cannot publish. Workers stage missing
paths under a live lease and Garimpo publishes them only on successful job completion.
See [cache and daemon setup](worker.md#binary-cache-uploads).

The default branch supplies the synced `garimpo.toml`. Its [push triggers](../README.md) select
additional branches and restrict tags. A `garimpo.toml` override replaces those triggers and
leaves the worker's repository `ci.toml` in use. A `ci.toml` override supplies the worker's steps
and Nix settings while the server continues to use the synced triggers.

### Before Merge Checklist

Upgrade the server to this version **before** adding `before_merge_check = true` to the project's
entry in `projects.toml`. Only the server needs the upgrade. Check that `garimpo / before merge`
appears on existing open pull requests, then make it a required check on GitHub to block merges.
It is separate from `garimpo / all`.

The check fails if any open pull request on that commit has unchecked tasks under a
`Before merge` or `Before merging` heading. A missing section passes. Editing the description
updates the check without a CI run. Anyone who can edit the description can tick a box, so the
check is a reminder and provides no security guarantee.

### Hold Bot Pull Requests

With `hold_bot_pull_requests = true`, a bot's push to a pull request records a **held** run. A held
run uses no worker slot, no evaluation and no Nix root. Its `garimpo / all` check stays queued and
says that it waits for a person, so branch protection doesn't pass. Pushes to other branches, and
pull requests that a person pushes to, run as usual.

A held run starts when a person does one of these:

- Pushes to the pull request's branch. This starts a new run and supersedes the held one.
- Presses **Run now** on the run's page, or runs the held commit from `/projects`.
- Calls the MCP tool [`trigger_run`](mcp.md#trigger_run) with the held commit or its branch.
- Comments `/garimpo run`, and nothing else, on the pull request.

The started run is the same run, at the priority of a person's run. Its wait counts from that moment.

Whoever starts it with **Run now**, `trigger_run` or the comment also
[vouches for its commit](design/008-placement.md#2-whose-code-a-worker-accepts): workers that accept
only commits that a person pushed, such as a workstation, build that run too. Read the change first.

For the comment, the GitHub App must subscribe to the **Issue comment** event and have read access
to issues or pull requests. garimpo checks the webhook's signature, then that:

- The sender is a GitHub user and not a bot, and wrote the comment.
- The comment's creation time is at least the held run's creation time. GitHub reports whole
  seconds, so if a comment arrives too early, post it again after the held check appears.
- GitHub reports them as `OWNER`, `MEMBER` or `COLLABORATOR` of the repository.
- They are in both `GITHUB_TRUSTED_SENDERS` and the project's `trusted_authors`.

garimpo ignores any other comment, and edits. A newer push from a bot supersedes the held run, so
each pull request has at most one. Turning the setting on also holds the pending bot runs of the
project. Runs that have started continue. Turning it off doesn't start held runs: start them as
above, or push again.

### Raise the Priority of Pull Requests

With `pull_request_priority = "high"`, the pull request runs that people start in the project get
`high` priority, the same as pushes. Use it for a project with short checks that unblock other work.

```toml
[[projects]]
repo = "lorenzolfm/homelab"
pull_request_priority = "high"
```

- It raises each pull request run that would get `normal` priority: a person's push, a bot's push to
  a pull request that a person has pushed to, and a held run that a person started.
- Pull requests that only bots have pushed to, scheduled runs, manual runs and pushes keep their
  priority. A shadow project's runs do too, even when the key is in `[defaults]`.
- It applies to runs created, or started from held, after the server reads the new file. Other runs
  keep the priority they have, also when they run again.
- The run page says `high priority (project setting)`. In the API and in the MCP tools,
  `priority_reason` is `project_setting`.
- Jobs of other projects that have waited for more than 45 minutes still get their turn. See
  [Lease Order](design/002-slots-and-runs.md#lease-order).

The first server version that accepts this key is the merge of
[#722](https://github.com/lorenzolfm/garimpo/pull/722). An older server refuses to start on
a key that it doesn't know. Deploy that version first, and add the key to homelab after.

An older server can't read a run that was raised either. Before you roll back to one, remove the key
and revert the migration `2026-12-25-060000-0000_pull_request_priority`, which sets those runs to
`normal`.

### Reuse Pull Request Results

When a pull request is merged and `main` gets the tree that the pull request was checked with, the
push run takes the results of the jobs that passed there and runs only the rest. The
[security policy](security-policy.md#results-reused-from-a-pull-request) has the rule. This is on
by default. To run every job on `main` again:

```toml
[[projects]]
repo = "lorenzolfm/homelab"
reuse_pull_request_results = false
```

- A merge or squash gives `main` the pull request's tree only if the branch was up to date with
  `main`. Otherwise every job runs.
- A project with a `cache` still runs its Nix builds, to publish them. They go to the worker that
  built them for the pull request if it has room, so most of them only upload.
- To run everything once, start a run of `main` by hand, or use **Rerun all jobs** on the push run.
- A reused job shows **Reused** on the run page and in the GitHub check, with a link to the run it
  came from. It has no log, worker or duration of its own.
- A worker older than the server sends no tree and no hashes, so nothing is reused until you
  upgrade it.

A server without [#704](https://github.com/lorenzolfm/garimpo/issues/704) refuses to start on this
key, and can't read a reused job. Deploy the server first, and add the key to homelab after. Before
you roll back, remove the key and revert the migration
`2026-12-26-010000-0000_reuse_pull_request_results`, which turns reused jobs into succeeded ones.

---

## 2. Add a Repo

1. Ensure the GitHub App has access to the repository (recommended: set repository access to **All repositories** once in GitHub Settings → Applications → Installed GitHub Apps → `garimpo` → Configure).
2. Add a `[[projects]]` block to the `garimpo-projects` ConfigMap in `lorenzolfm/homelab` (`apps/garimpo/`) — or copy the ready-to-paste block directly from the **Undeclared repositories** section on `/projects`:

   ```toml
   [[projects]]
   slug = "<slug>"
   repo = "lorenzolfm/<repo>"
   ```

3. Open a PR in `lorenzolfm/homelab`, merge it, and wait for Argo CD to sync the ConfigMap.
4. Within ~1 minute (kubelet ConfigMap propagation + 5-second reload tick), verify:
   - `kubectl logs deploy/garimpo -c garimpo` shows `reloaded projects from projects.toml` along with `resolved GitHub App installation ID for project` and `resolved GitHub repository ID for project`.
   - `/projects` lists the repo with the **managed in git** badge (or fails loudly if the GitHub App cannot see that repository).
   - Pushing a commit or opening a PR triggers a build with no UI configuration step, and `/projects` displays whether the repo's root flake has `checks.x86_64-linux`.

### Turn On Its Loops

A project starts without [loops](design/009-loops.md). Add them in the app, or from
[a file](design/011-loop-templates.md#set-up-projects-from-a-file):

```sh
kubectl exec -i deploy/garimpo -c garimpo -- /proc/1/exe admin loops apply < loops.toml
```

It prints what it added and what it kept, and changes nothing that the project already has. Loops with
pages wait until [a runner with a browser](analyst.md#pages-need-a-browser) runs.

### Remove or Disable a Repo

1. Either delete its `[[projects]]` block from `projects.toml` (or set `enabled = false`), open a PR in `lorenzolfm/homelab`, and let Argo CD sync.
2. When removed from `projects.toml`, `garimpo` sets `enabled = false` and emits one log line:
   `disabled project removed from projects.toml`.
3. Verify:
   - `/projects` shows the project marked **managed in git** and **disabled** ("Run…" is disabled, webhooks reject new runs).
   - Past runs remain visible in `/runs` and `/runs/<id>`.

---

## 3. Add a Machine

Pairing tokens are single-use, expire in at most 24 hours (`--ttl <=24h`), and are bound to the declared `--machine <name>`. A worker with a different `--name` is rejected with `PermissionDenied` without consuming the token.

### Step 1: Mint a Machine-Bound Pairing Token

Run against the `garimpo` pod. **stdout prints only the raw token** (suitable for direct piping into `kubeseal` or `sops`), while human-readable metadata (`token id`, `machine`, `expires_at`) goes to stderr:

```bash
kubectl exec deploy/garimpo -c garimpo -- \
  /proc/1/exe admin pairing-token create \
    --machine <machine-name> \
    --ttl 24h \
    --label nix \
    --accept person-pushed
```

- `--machine <name>` must match the worker's `--name` (lowercase words joined by `-`, e.g., `homelab-2`, `desktop`, `macbook`).
- `--ttl` accepts `s`, `m`, `h` units (e.g. `15m`, `1h`, `24h`; defaults to `15m`; maximum `24h`).
- `--accept any-run`, `--accept person-pushed`, or `--accept-project <slug>` says [whose code the machine runs](worker.md#whose-code-a-worker-accepts). Without it the machine pairs but accepts no job until `admin worker update` sets the rule. Re-pairing starts over, so pass it again.
- `--label` is optional and repeatable; server-side labels on the token are merged into the worker's labels on pairing. The label `deploy` is reserved for [workers that run steps with secrets](worker.md#steps-with-secrets).

### Step 2a: Enroll a Homelab Kubernetes Worker (`kubeseal`)

Pipe the token straight into a SealedSecret in `lorenzolfm/homelab` (`apps/garimpo/`):

```bash
kubectl exec deploy/garimpo -c garimpo -- \
  /proc/1/exe admin pairing-token create --machine homelab-2 --ttl 24h --accept any-run \
  | kubectl create secret generic garimpo-worker-homelab-2-token \
      --namespace default \
      --from-file=token=/dev/stdin \
      --dry-run=client -o yaml \
  | kubeseal --scope strict --format yaml \
  > apps/garimpo/garimpo-worker-homelab-2-token.sealedsecret.yaml
```

Commit and push the SealedSecret + worker manifest (`--name homelab-2`, `--token-file /run/secrets/token`, `--state-dir /var/lib/garimpo-worker`). Once Argo CD syncs and the worker starts:
- On first boot (no `<state-dir>/credential`), `garimpo-worker` redeems `--token-file`, writes `<state-dir>/credential` (`0600`), and begins heartbeating.
- On subsequent restarts, `garimpo-worker` uses `<state-dir>/credential` directly; the consumed pairing token is ignored.

### Step 2b: Enroll a NixOS or nix-darwin Machine (`sops`)

1. Put the token from `garimpo admin pairing-token create --machine <name> --ttl 24h` into the host's sops secret file in `lorenzolfm/nixos`:

   ```bash
   TOKEN="$(kubectl exec deploy/garimpo -c garimpo -- \
     /proc/1/exe admin pairing-token create --machine desktop --ttl 24h \
       --accept person-pushed)"
   sops --set "[\"garimpo_worker_token\"] \"${TOKEN}\"" secrets/desktop.yaml
   unset TOKEN
   ```

2. Point `services.garimpo-worker` at the decrypted sops path:

   ```nix
   services.garimpo-worker = {
     enable = true;
     name = "desktop";
     serverUrl = "http://garimpo.tail174781.ts.net:50051";
     tokenFile = config.sops.secrets.garimpo_worker_token.path;
     stateDir = "/var/lib/garimpo-worker";
     labels = [ "desktop" "nix" ];
   };
   ```

3. Commit, push, and rebuild the host (`nixos-rebuild switch` or `darwin-rebuild switch`).

### Step 3: Verify Online Status

- Open `/machines` in the web UI (auto-refreshes every 5 seconds) — the machine appears **online** with its platform, hardware, capabilities, labels, and heartbeat timestamp, with no UI enrollment step.
- Or check from the CLI:

  ```bash
  kubectl exec deploy/garimpo -c garimpo -- /proc/1/exe admin worker list
  ```

---

## 4. Re-Pair a Machine That Lost Its State Directory

Because `garimpo` enforces one active (non-revoked) worker per machine name, a machine whose `--state-dir` (specifically `<state-dir>/credential`) was wiped cannot pair under the same name until the old worker record is revoked.

1. **Revoke the old worker record** (this immediately invalidates the lost credential, marks the old row `revoked`, and releases any stale leases):

   ```bash
   kubectl exec deploy/garimpo -c garimpo -- \
     /proc/1/exe admin worker revoke --machine <machine-name>
   ```

2. **Mint a fresh pairing token** bound to `<machine-name>`:

   ```bash
   kubectl exec deploy/garimpo -c garimpo -- \
     /proc/1/exe admin pairing-token create --machine <machine-name> --ttl 1h --accept <rule>
   ```

3. **Update the encrypted token in git** (`kubeseal` SealedSecret in `lorenzolfm/homelab` or `sops` secret in `lorenzolfm/nixos`), commit, and sync/switch.
4. **Ensure `<state-dir>/credential` is absent** on the machine (already gone if the state dir was lost) and restart the worker (`kubectl rollout restart` or `systemctl restart garimpo-worker` / `launchctl kickstart`).
5. **Verify** in `/machines` (or `admin worker list`) that the new worker row for `<machine-name>` is **online** (the old row stays visible in history as **revoked**).

---

## 5. Revoke a Machine

To permanently decommission a machine or respond to a suspected credential compromise:

1. **Revoke immediately in the control plane** (clears `token_sha256`, transitions status to `revoked`, terminates active leases, and reports failed Check Runs to GitHub):

   ```bash
   kubectl exec deploy/garimpo -c garimpo -- \
     /proc/1/exe admin worker revoke --machine <machine-name>
   ```

   Running workers receive `Unauthenticated` on their next heartbeat and exit cleanly.

2. **Remove the machine from git**:
   - **Homelab**: remove the worker deployment and SealedSecret from `lorenzolfm/homelab` `apps/garimpo/` and merge.
   - **NixOS / nix-darwin**: set `services.garimpo-worker.enable = false`, remove the sops token entry in `lorenzolfm/nixos`, and switch.
3. **Clean up local state** on the retired host if desired (`rm -rf /var/lib/garimpo-worker`).
4. **Verify** in `/machines` or `admin worker list` that `<machine-name>` shows as **revoked**.

---

## 6. Sentinel Sweep Deployment (`lorenzolfm/homelab`)

The `garimpo` server sweeps every 5 minutes and stores suggestions, which a person files from the
inbox ([design note 007](design/007-sentinel.md)). Without the settings below it still runs the
project probes, but holds each finding, because it has no GitHub to file on. The settings go on the
server's Deployment in `lorenzolfm/homelab`. No CronJob is needed. Start with
`examples/sentinel-garimpo.toml` for `garimpo`-only probes or `examples/sentinel-homelab.toml`
to sweep every homelab service and route findings per repository (`garimpo`, `elo`, `serialmint`,
`lune`, `hohoyou`, `despesas`, `palheiro`, and fallback `homelab`).
[The design note](design/007-sentinel.md#the-homelab-probes) says what each probe means and what to
do.

A server refuses to start on a key that it doesn't know. When a new version of the example uses a
new key, such as `logql` or `exclude`, deploy the server first and copy the file to homelab after.

### Required Environment and Credentials (SealedSecret)

Configure non-secret runtime environment variables on the `garimpo` container:

- **`SENTINEL_CONFIG`:** path to the mounted `sentinel.toml` ConfigMap file.
- For [project test probes](design/007-sentinel.md#project-test-probes), the CLI needs
  `DATABASE_URL` too. The server has it already.
- **`GRAFANA_URL`:** in-cluster Grafana API base URL (for example `http://grafana:3000`); this is
  separate from `[sentinel].grafana_url` in `sentinel.toml`, which sets the public browser URL
  for Explore links in GitHub issues.

Create and seal tokens with `kubeseal --scope strict` (tracked in `#110`):

1. **`grafana-token` (`GRAFANA_TOKEN_FILE`):** a Grafana service account with the **Viewer** role
   only. Viewer can query the Mimir/Loki datasource proxy and read Grafana-managed alerts, and
   cannot modify dashboards, alerts, or users.
2. **`github-token` (`GITHUB_TOKEN_FILE`):** a fine-grained PAT scoped strictly to the routed
   repositories with **Issues: read and write** (no `contents` or `pull_requests` permissions).
   Sentinel trusts only ledger issues authored by this token's login (or `SENTINEL_GITHUB_LOGIN`
   for an App installation token). Create the `sentinel` label in each routed repository once.
3. **Optional AI triage (`#109`):** `GARIMPO_MCP_URL` + `GARIMPO_MCP_TOKEN_FILE` (`read` scope),
   `MODEL_API_KEY_FILE` + `MODEL_NAME` (+ optional `MODEL_PROVIDER` / `MODEL_API_URL`), and
   `SENTINEL_MODEL_STATE_FILE` on a small PVC for the 24-hour call budget.

### Network Policy and Preview

- **Network:** the server needs `api.github.com`, `grafana:3000` and, if AI triage is on, the model
  API. Homelab's `garimpo-allow` policy already has `grafana:3000` and public `:443`.
  `apps/grafana/netpol.yaml` must allow TCP `3000` from `app: garimpo` in namespace `default`.
- **Preview first:** run a sweep in the pod. It prints the plan and the text of each suggestion, and
  stores and files nothing:

  ```bash
  kubectl exec deploy/garimpo -n default -c garimpo -- /proc/1/exe sentinel sweep
  ```

### Operate

- **Stop it:** `garimpo admin sentinel pause --reason <text>` stops sweeps, suggestions, filing and
  queued writes. `garimpo admin sentinel resume` starts them again. The inbox shows the pause.
- **See what waits:** the inbox at `/inbox`, or `garimpo admin sentinel status` and `list`. The last
  sweep, its plan and the budgets are at `/inbox/checks`.
- **Limit it:** the `max_suggestions_*` budgets in `sentinel.toml` cap suggestions per hour and per
  day, over all repositories and for each one. Critical findings are counted apart, so less urgent
  ones can't use up their share.
- **Watch it:** import [the dashboard](dashboards/sentinel.json). The
  [metrics](observability.md#domain-ci-queue-worker-and-github-metrics) start with
  `garimpo_sentinel_`.
- **Muting and regression tracking:** close a Sentinel issue as **not planned** to mute its
  fingerprint permanently (until reopened manually). Close as **completed** when fixed; if the
  signal returns, Sentinel suggests reopening it as a regression. For standing noise, add a
  `[[mute]]` entry to `sentinel.toml`.

---

### Integrations

`INTEGRATIONS_DIR` is the path of a mounted ConfigMap with one TOML file for each project. garimpo
reads it at boot, and a wrong file fails the boot. [Integrations](integrations.md) has the files, the
database roles and the secrets to mount.

## 7. Deploy garimpo

On a push to `main`, once all deploy gates pass, garimpo's own `deploy` step
(`ci.toml`, `nix/deploy.sh`) pushes the four images that homelab pins to GHCR (`garimpo`,
`garimpo-web`, `garimpo-worker` and `garimpo-analyst`) and moves homelab's pins in one pull
request, with homelab's `image_deploy.py`. The `publish` and `deploy` jobs of
`.github/workflows/ci.yml` do the same from GitHub, only when [started by
hand](#when-garimpo-is-broken).

Homelab pins neither `garimpo-fuzz` nor `garimpo-mutants`. The nightly fuzz and mutation runs pull
their `main` tag, so [another step](#the-fuzz-and-mutants-images) pushes them once a day.

### What the step does

1. Reads the pins in homelab's `main` and decides what to move. The server and the web app always
   move, together. The worker and the analyst move only when their inputs changed since the commit
   homelab pins for them. The Nix daemon observer in homelab's `apps/garimpo/nix-daemon.yaml` runs
   the worker image, but a new pin there restarts the daemon and fails every build in it. So it moves
   with the worker only when `OBSERVER_INPUTS` (`nix/deploy.nix`) changed since the observer's own
   pin. If not, the step passes `--keep-observer` to homelab's `image_deploy.py`. A change that
   reaches the observer only through another file, such as `worker/src/lib.rs` or `Cargo.lock`,
   doesn't move it: bump its pin in homelab by hand.
2. Runs the `migrations-only-grow` rule of `dev lint` against the commit homelab pins. The
   `lint-base` step compares with the previous push, so it can miss an earlier violation.
3. Pushes the four images as `sha-<commit>` and `<commit>`, then `main` if the commit is still its tip.
4. Uploads the packages `garimpo`, `web` and `garimpo-worker` to the
   [public cache](#the-public-cache). If that fails, it says so in its log and deploys anyway.
5. Reads homelab again and has `image_deploy.py` push the pins to homelab's `main`. If `main` refuses
   the push, that script merges a pull request instead.
6. Reads homelab once more. If an older deploy landed on top, it deploys once more.

| homelab pins | The step |
| --- | --- |
| This commit | Passes and changes nothing, unless the worker or the analyst still has to move |
| A newer commit of `main` | Passes and changes nothing |
| An older commit in this commit's history | Deploys |
| Anything else: an unrelated commit, pins that disagree, a missing pin or one without a digest | Fails and changes nothing |

If the pins disagree, make them agree in homelab, then rerun the step. It also fails before the pull
request if a secret is missing or an image upload fails.

The secrets are `GHCR_USERNAME`, `GHCR_TOKEN` (`write:packages` only), `HOMELAB_REPO_TOKEN`
(Contents and Pull requests on homelab), `HOMELAB_DEPLOY_KEY` (homelab's write deploy key, which only
`image_deploy.py` gets) and `CACHIX_AUTH_TOKEN` (write access to the cache `garimpo` only), on the
project's Secrets tab, for `refs/heads/main`.

### The deploy restarts garimpo

Once the pull request merges, Argo CD replaces the server and, if its pins moved, the worker that
runs the step. The step can then end as failed or lost although the deploy worked. Garimpo doesn't
[run it again by itself](worker.md#automatic-retries), not even when the old worker shuts down
cleanly, because the step has secrets and doesn't say `safe_to_retry = true`. After the merge it only
checks homelab again, so nothing is lost:

- **Did it deploy?** Homelab's pins say so. The deploy worked if `garimpo` and `garimpo-web` name the
  commit, or a newer one:

  ```bash
  git -C <homelab> fetch origin
  git -C <homelab> grep -nE 'ghcr.io/lorenzolfm/garimpo(-web|-worker|-analyst)?:' origin/main -- apps
  ```

- **Rerun the step** to turn the run green. If homelab pins this commit or a newer one, it passes
  without pushing or changing anything.
- If it was cut off before the merge, homelab's pull request may still be open with auto-merge on,
  and can merge without the step. A rerun or the next push replaces it.

Argo CD takes about 3 minutes to replace the worker, and once took 14. If the worker's pin moves, the
step tells the old worker to [wait for the new one](worker.md#deploys-that-replace-their-own-worker),
so other projects' deploys stay queued until the new worker runs them. If Argo CD doesn't replace it
within 15 minutes, the old worker takes jobs again. Look at the sync of the `garimpo` app then,
because a later replacement cuts off the deploy that runs at that moment. The worker also waits if the
step fails before it moves the pin. To end the wait early, delete the pod of the deploy worker.

The step links the images under `/nix/var/nix/gcroots/deploy` before it opens the pull request, not
after the merge, because it may not get that far. The links keep the build, so the next deploy
doesn't start from nothing.

### What a deploy builds

The deploy worker has its own Nix store and no shared cache. It gets only its
[flake inputs](worker.md#flake-inputs-of-a-deploy) from CI. Its `/etc/nix/nix.conf` controls
build parallelism. So a deploy takes as long as what the push changed takes to build:

| The push changes | The deploy builds |
| --- | --- |
| Only `frontend/` | The web app, then the four image archives. It compiles no Rust |
| The code of a crate | Each program that includes the crate, then the image archives. `nix_cache_core` is in the server and in both workers, and `runner` only in the workers |
| `migrations/` or `.env` | The server, then the image archives |
| `proto/` | The server, the analyst, both workers and the web app, then the image archives |
| `Cargo.toml` or `Cargo.lock` | The dependencies too, before the three binaries |
| Only docs, `ci.toml` or workflows | The four image archives |

The deploy worker builds most of this [while the checks run](design/012-prepare-commands.md): the
step's `GARIMPO_PREPARE` in `ci.toml` builds `.#deploy`, whose closure has the four images and the
public packages. It pushes and publishes nothing. The step's log starts with how that went. If it
failed or was stopped, the step builds the rest itself.

Both build with `scripts/evaluate-first.sh`. It evaluates `.#deploy` in a process that exits, and
then builds the derivation by its path. With `nix run .#deploy`, the evaluator would keep its 3 GiB
next to the compilers until the build ends, because the deploy worker has no Nix daemon.

The image archives change with each commit, because each image names its commit in a label and in
its environment. The binaries don't: the server reads its commit from `GARIMPO_COMMIT` when it
starts, and the `jobs-ignore-commit` step fails if a Rust derivation changes with the commit or with
`frontend/`. A released image whose `GARIMPO_COMMIT` is missing or isn't a commit doesn't
start. A build of no commit, like a local one, sets `none`, as `.env` does.

### The public cache

[garimpo.cachix.org](https://garimpo.cachix.org) lets people install garimpo on `x86_64-linux`
without compiling it, as [the quick start](quickstart.md) says. garimpo's own CI doesn't use it.

- Cachix signs what it gets. Whoever has `CACHIX_AUTH_TOKEN` can put programs on every machine that
  trusts the cache, so only the deploy worker gets it. If it leaks, revoke it in Cachix first.
- Only this step uploads. A commit that it skips because a newer one is ready is never in the cache,
  and neither is a deploy from GitHub Actions.
- The free plan has 5 GB, about a week of pushes at 40 MB each. When it is full, Cachix deletes what
  nobody used for the longest time. The last three versions of each package are pinned and stay.
- The deploy worker compiles `garimpo-worker` twice: static for the image, and dynamic for the cache.

### The fuzz and mutants images

The `publish-batch-images` step (`ci.toml`, `nix/publish-batch-images.sh`) builds and pushes
`garimpo-fuzz` and `garimpo-mutants`, with the same tags as a deploy and the same rule for `main`.
The `batch-images` schedule in `garimpo.toml` runs it at 01:00 America/Sao_Paulo each day, before
the fuzz slot at 03:00. Both image builds and smoke tests must pass before the step pushes
either image. A failed build or smoke test marks the run as failed.

- It runs only in a scheduled or manual run of `main`, never on a push, and the `deploy` step runs
  only on a push. So a scheduled run doesn't deploy, and a deploy doesn't build these two images.
- Its only secrets are `GHCR_USERNAME` and `GHCR_TOKEN`. It can't change homelab.
- It runs on the deploy worker, which takes one job at a time. A scheduled run has low priority, so
  a deploy that already waits goes first, unless this step has been ready for
  [over 45 minutes](design/002-slots-and-runs.md#lease-order). A deploy pushed while the step runs
  waits for it to end.
- It links its two images under `/nix/var/nix/gcroots/deploy` too, so the next run builds only what
  changed. The deploy's links and its own don't replace each other.
- To run it by hand, start a manual run of the `main` branch: **Run…** on the Projects page, or
  the MCP tool `trigger_run` with `main` as its `ref`. `trigger_run` with a commit's SHA runs a ref
  that is no branch, so it skips the step. A manual run executes every other step too, as a
  scheduled one does.

### The weekly checks

Two steps check `main` once a week, in the run that the `batch-images` schedule starts on Mondays
(UTC). On other nights they pass without checking anything, and say so in their summary. A
manual run of any branch always checks. Pushes and pull requests leave both steps out.

| Step | What it checks | If it fails |
| --- | --- | --- |
| `vulnix` | The runtime closures of the services against NVD. It tries three times, 10 minutes apart, if vulnix itself fails, for example because NVD is down or is replacing its archives, which it does daily around 08:15 UTC | Update the package, or list the CVE in `vulnix.toml` |
| `properties` | The tests on a new random seed, with 2048 cases for each property | Run the command from the log or the step summary in the dev shell, on the same commit |

- `deny` and `npm-audit` run in every run, so also in these.
- The day is the one on which the run was created. A rerun on Tuesday of Monday's run checks again.
- `properties` builds the `test` check with other settings. Its Postgres is inside the build, on
  disk, so Nix removes it however the sweep ends. It doesn't use `dev test` because the worker on
  homelab-2 has no `/bin/sh`, which Postgres needs to start.
- `properties` runs only on a worker with the label `big`, which is the desktop. The build needs about
  10 GiB, but garimpo doesn't count what a step builds, so on homelab-2 it put the sweep beside other
  builds and the Nix daemon ran out of memory.
- Every nightly run has the `properties` step, also when it checks nothing. While the desktop is off,
  no nightly run ends, and garimpo only notifies when a run ends. So until the desktop is back, you
  also don't hear about a failed scan or a failed push of the nightly images.
- garimpo doesn't make up for a missed schedule. If it is down at 04:00 UTC on a Monday, nothing
  checks `main` that week, unless you start a manual run.
- The deploy never waits for these steps, and `publish-batch-images` doesn't either.

**garimpo reports no scheduled run on GitHub.** A failure reaches you only through a channel on the
project's **Notifications** page, with the event **Run failed** and the trigger **Schedule**. It also
covers the nightly images. Without that channel, nobody hears about a failed weekly check.

`.github/workflows/scheduled-checks.yml` still runs `hardening-drift` on GitHub each Monday, because
it needs a GitHub token. GitHub sends an email when it fails.

### When garimpo is broken

Neither way out needs garimpo. Start with the revert, which is the fastest.

| Situation | Way out |
| --- | --- |
| The new version is broken and the one before worked | **Revert in homelab** |
| The fix is on `main`, but garimpo can't run the `deploy` step | **Deploy from GitHub** |
| There is no version to go back to, or the database can't go back | **Deploy from GitHub**, with the fix on `main` |
| garimpo can't report `garimpo / all`, so the fix can't merge | Revert in homelab. If that isn't possible, [disable the rule](https://github.com/lorenzolfm/homelab/blob/main/apps/garimpo/README.md#recover-when-garimpo-cannot-check-its-own-fix) for the merge |

**Revert in homelab**

1. Cancel garimpo's runs on `main` that haven't deployed yet, and close an open homelab pull request
   from `deploy/garimpo`. Either could bring the broken version back.
2. Check the migrations of the version you leave. Each one must work with the release before it, so
   going back one deploy is safe. Check each migration before going back further.
3. Revert the deploy's pull request in homelab and merge it. GitHub Actions runs its checks.
4. Fix or revert the change on garimpo's `main`, but keep its migrations as they are. The database
   already ran them, homelab's pins no longer show that, and `lint` rejects a commit that edits or
   removes one. Until then, a rerun of the broken commit's `deploy` step, or the next push, deploys
   it again.

**Deploy from GitHub**

1. Cancel garimpo's running `deploy` step, if there is one, so only one side deploys.
2. Start the workflow. It runs every check, pushes the images and moves homelab's pins:

   ```bash
   gh workflow run ci.yml --repo lorenzolfm/garimpo --ref main
   ```

3. It runs on GitHub's machines, so homelab-2 can be down. The checks take about an hour if the
   dependencies or anything in `nix/` changed since the last cached build, and less otherwise. A push
   to `main` with such a change and a job every five days keep that cache warm.
4. If the worker moves, the Nix daemon's observer moves too, even if its code is the same. That
   restarts the daemon and fails every build in it.

This needs `HOMELAB_REPO_TOKEN` in the repository's GitHub secrets, so keep it there after the switch.
