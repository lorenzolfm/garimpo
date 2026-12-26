# Self-Hosted CI Security & Anti-DoS Policy

This document defines the mandatory security invariants, copy-pasteable guardrails, dispatcher validation rules, runtime isolation controls on `homelab-2`, and future microVM evaluation for running self-hosted CI across `lorenzolfm`'s public and private repositories.

Related tracking: [`lorenzolfm/garimpo#4`](https://github.com/lorenzolfm/garimpo/issues/4), [`lorenzolfm/garimpo#5`](https://github.com/lorenzolfm/garimpo/issues/5), [`lorenzolfm/garimpo#203`](https://github.com/lorenzolfm/garimpo/issues/203), [`lorenzolfm/garimpo#204`](https://github.com/lorenzolfm/garimpo/issues/204), [`lorenzolfm/homelab#520`](https://github.com/lorenzolfm/homelab/issues/520), [`lorenzolfm/homelab#704`](https://github.com/lorenzolfm/homelab/issues/704).

---

## 1. Non-Negotiable Invariants & Threat Model

### Hard Invariants

1. **Zero untrusted execution on self-hosted machines:** CI jobs on `homelab-2` (or any future self-hosted worker, including `garimpo` / `nixos` / `macbook`) **must never** execute code from a fork pull request. All fork PRs on public repositories (`elo`, `serialmint`, `garimpo`, `lune`, `nixos`, `wt`, etc.) must run exclusively on free GitHub-hosted `ubuntu-latest` runners. Same-repo events (`push`, `workflow_dispatch`, `schedule`, and same-repo `pull_request` where `head.repo.full_name == github.repository`) may use `homelab-2` regardless of actor (including repo-authorized bots) while `lorenzolfm` is the sole human contributor ([`#204`](https://github.com/lorenzolfm/garimpo/issues/204), [`lorenzolfm/homelab#704`](https://github.com/lorenzolfm/homelab/issues/704)); once other people contribute, [`#203`](https://github.com/lorenzolfm/garimpo/issues/203) tracks introducing a declared per-repo actor allowlist.
2. **Zero host or cluster secret exposure.** Keep infrastructure secrets out of runner
   environments, including `sops` age keys, SSH keys, cluster-admin `kubeconfig`, Tailscale
   admin/auth keys, long-lived GitHub PATs, App private keys, and cache signing keys.
3. **No single layer is trusted alone:** Workflow YAML is attacker-controlled on pull requests. Every boundary must fail closed independently across four active layers (plus a fifth microVM layer if third-party execution is ever reconsidered).

### Defense-in-Depth Architecture

```mermaid
flowchart TD
    Event["GitHub Event (push / pull_request / dispatch / schedule)"]
    L1{"Layer 1: Repo Setting (all_external_contributors)"}
    L2{"Layer 2: Workflow runs-on / if Guard"}
    GHA["GitHub-Hosted Runner (ubuntu-latest)"]
    L3{"Layer 3: Webhook Dispatcher (HMAC + workflow_run)"}
    Deny["Reject / Cancel Job (Never Spawn Runner)"]
    L4["Layer 4: Hardened Ephemeral Pod on homelab-2"]

    Event --> L1
    L1 -- "Unapproved external fork PR" --> Blocked["Blocked awaiting maintainer approval"]
    L1 -- "Trusted or approved" --> L2
    L2 -- "Fork PR / disallowed event" --> GHA
    L2 -- "Same-repo + allowed event" --> L3
    L3 -- "Any check fails (incl. tampered YAML)" --> Deny
    L3 -- "All fail-closed checks pass" --> L4
```

### Threat Matrix

| Threat / Attack Vector | Impact if Unmitigated | Primary Controls |
|---|---|---|
| Fork PR edits `.github/workflows/*.yml` to hardcode `runs-on: self-hosted` | Arbitrary code execution (RCE) on `homelab-2` | Layer 1 (`all_external_contributors`), Layer 3 (scale-to-zero JIT dispatcher inspects `workflow_run` before spawning) |
| Repeat external contributor opens a malicious fork PR | Bypasses GitHub's default `first_time_contributors` policy | Layer 1 (`all_external_contributors` enforced via [`scripts/harden-public-repos.sh`](../scripts/harden-public-repos.sh)) |
| Maintainer clicks "Approve and run" or "Re-run" on a fork PR | `github.actor` / `sender.login` becomes `lorenzolfm` while running untrusted fork code | Layer 2 (`head.repo.full_name == github.repository`), Layer 3 (`workflow_run.head_repository.id == repository.id` + same-repo PR check) |
| Workflow uses `pull_request_target`, `issue_comment`, or `workflow_run` | Bypasses `github.event_name != 'pull_request'` checks; executes untrusted code with repo secrets | Layer 2 (explicit event allowlist + ban on dangerous triggers), Layer 3 (event allowlist on `workflow_run.event`) |
| `generate-jitconfig` queued-job race on a shared repo label | An untrusted queued job steals a JIT runner spawned for a concurrent trusted job | Layer 1 (blocks untrusted runs from queuing), Layer 3 (pre-spawn check refuses/cancels when untrusted queued runs exist) |
| Secret theft in CI | GitHub or cluster compromise | No PAT, App key or service account token |
| A pull request's step reads a deploy's secrets, or taints the Nix store it builds from | Deploy credential theft | [Only a deploy worker gets secrets](#project-secrets) |
| A pushed commit runs code on the deploy worker before its checks pass | Theft of the deploy worker's credential | [Prepare commands](#prepare-commands) get no secrets and only run for the default branch. Protect that branch |
| Runner lateral movement | Internal service access | [Layer 4 egress rules][runner-egress] |
| Resource exhaustion / DoS on `homelab-2` (fork bombs, disk fill, parallel flood) | Starves homelab services or fills `/mnt/data` NVMe | Layer 2 (`concurrency` + `timeout-minutes`), Layer 3 (global & per-repo concurrency caps), Layer 4 (pod CPU/RAM/`ephemeral-storage` limits, lower `PriorityClass`, `activeDeadlineSeconds`) |
| Binary cache poisoning | Tainted build outputs | [Restrict uploads](#garimpo-cache-uploads), [separate machine builds](#builds-from-registered-machines) |
| A pull request's result hides a failure on `main` | Unchecked code gets deployed | [Reuse only the same job of a trusted run on the same tree](#results-reused-from-a-pull-request) |

[runner-egress]: #hardened-calico-networkpolicy-manifests

The Layer 4 policy protects LAN, cluster and Tailscale services such as Bitcoin/LND, Postgres,
Immich and Jellyfin. It limits the runner to DNS, public HTTPS and the Garimpo cache listener.

### Project secrets

Who may receive a project secret, and where, is the server's decision:

- The run is for a branch or tag that the secret's pattern matches. Pull request runs, including
  those from trusted authors, never qualify.
- The step lists the secret in `ci.toml`. A step whose run may not receive every secret it lists
  fails without reaching a worker.
- The worker has the label `deploy`. It gets no other job, whatever labels the job asks for, so no
  code from a pull request reaches its Nix store. The worker checks this again for each lease, and
  for each [prepare command](#prepare-commands).
- A deploy can't upload to a Garimpo cache, and reads only its flake inputs from one. The server
  sends just content-addressed paths without references, and the deploy worker accepts one only if it
  has the hash in the commit's `flake.lock`. See
  [what crosses over](worker.md#flake-inputs-of-a-deploy).

Anyone who can push to a matching branch or tag can use its secrets, so protect those refs. See
[how to run a deploy worker](worker.md#steps-with-secrets).

### Prepare commands

A step with secrets can name a [prepare command](design/012-prepare-commands.md), which the deploy
worker runs **before the run's checks have passed**. This doesn't change whose code the deploy
worker runs, but it changes when:

- **Whose code:** only a push to the project's default branch whose run may receive every secret of
  the step. The server checks this when it lists the command and when it hands it out, and the
  worker checks the event, the branch and the step again. A pull request never qualifies, and
  neither does a tag, another branch, or a manual or scheduled run.
- **What it gets:** the step's `env` and a checkout of the commit. The server's answer has no field
  for secrets, and the worker resolves none. As for every job, only the worker's own `git fetch`
  uses the clone token. The command reads no Garimpo cache and can't upload to one.
- **What it can leave behind:** only what a step with secrets could. It runs alone, in its own
  scratch and cache directories. The worker kills its processes and deletes those directories before
  it fetches anything for a deploy. Builds stay in the deploy worker's Nix store, where each path is
  named after the inputs that produced it.

The deploy still waits for every check, and only then receives its secrets. What a project gives up:
code that fails the checks no longer stays off the deploy worker. It finds no secret there, but it
can do what [any step on that worker can](worker.md#isolation-between-steps): read the worker's
`credential` file and lease steps with it. So the people who can push to the default branch must be
people who may deploy. That was already true, because they can also change the checks. If a
project's checks are what keeps a careless or stolen push from deploying, leave `GARIMPO_PREPARE`
out.

### Garimpo cache uploads

Garimpo signs narinfos with a sealed server key for each named cache. Limit read
access to authorized tailnet devices and Nix daemons. Treat every project that can
upload to the same cache as a trusted producer. Restrict writes to protected branches.

Only pushes to an enabled project's default branch and explicitly configured additional
branches qualify. Pull requests, including those from trusted authors, cannot publish.
For `QueryMissingPaths` and `UploadNar`, Garimpo authenticates the worker, matches the
live job and lease IDs, and checks expiry, branch and cache. It rechecks authorization
when the stream finishes. A successful job completion publishes the staged metadata
atomically. An expired, superseded or cancelled lease cannot publish.

Workers skip paths signed by a cache's [upstream keys](worker.md#upstream-caches). Both the
worker and the server verify these signatures, so a job cannot keep a path out of the
cache or exempt it from retention rules by attaching a false one.

Workers upload over their existing gRPC connection. Secure that channel because it
delivers the trusted public key and cache origin. Keep worker credentials and sealing
keys out of job environments. See [worker setup](worker.md#binary-cache-uploads).

### Builds from registered machines

By default, only CI builds what CI uses. An operator can
[register a machine](worker.md#builds-from-a-registered-machine), and CI then also downloads
what that machine's Nix daemon built. A check can therefore pass, on `main` too, without
running on a CI worker. Register only machines whose root user and Nix daemon you trust as much
as `homelab-2`.

What the signature proves:

- The daemon signs what it builds, with a key that only root can read. Programs and agents
  running as a normal user can publish real builds and can't forge one.
- This holds only if that user is not in the daemon's `trusted-users`, can't become root
  without a password and can't read the key, and if the build sandbox is on.
- It doesn't prove that the build was reviewed or comes from a pushed commit. Nix computes the
  path from the inputs, so CI only asks for a path if its own evaluation leads there.

What Garimpo enforces:

- The server checks the signature before it takes the bytes, and checks the bytes against the
  signed hash. It stores neither the deriver nor the content address a machine claims, because
  the signature doesn't cover them. The upload itself needs no other credential, so keep the
  gRPC port on the private network.
- Machine builds have a separate URL, signature, age limit and size limit. The cache's own key
  never signs them, and the server refuses a worker's upload of a path that a machine signed,
  also after the machine was revoked.
- Deploy workers don't use them. Image publishing on GitHub Actions doesn't trust their keys.
- The job log names the machine that built a job's outputs.

Registration applies to every cache and project on the server, because the workers' Nix store is
shared between them. Revoking stops uploads and downloads at once. Paths that a worker already
downloaded stay in its store until you
[delete them](worker.md#revoke-a-machine); until then, jobs with such an output fail. If a
worker can't check a job's outputs, the job log says so, but the job doesn't fail.

### Results reused from a pull request

A push to the default branch can take a job's result from a pull request run instead of running the
job again. That makes a result from before the merge count on `main`, so all of this must hold:

- **The same job.** Both runs are of the same project and have the same git tree. The job has the
  same name, kind, architecture and definition. The worker that evaluates the run reads the tree id
  from its own checkout and hashes the definition: for a step, everything `ci.toml` says about it,
  the labels it requires and `GARIMPO_BASE_SHA`; for a Nix build, its derivation and labels.
- **A trusted run.** Garimpo itself ran the job, in a pull request run that a webhook started and
  that succeeded. Such a run starts only if the project trusts the pull request's author and the
  person or bot that triggered it, and never for a fork. The project must still trust the one that
  triggered it when `main` is pushed. A held run that a person released is never a source, and
  nothing is reused in a project that trusts any author. A reused result is never the source of
  another one.
- **No secrets, no deploy.** A step that declares secrets always runs. So does a step that keeps
  artifacts, a step with another `when.status` than `"on_success"`, and every job that needs a job
  that runs.
- **Published builds are built on `main`.** In a project with a Garimpo cache, every Nix build runs
  again, because [only a push publishes](#garimpo-cache-uploads). So does a step that runs
  `nix flake check`, or whose command mentions `nix build` or `nix-build`, also in a shell script
  in `ci.toml`. Placement prefers the worker that built the same derivation, so usually only the
  upload is left to do.

The server decides. The database refuses a reused job unless its run is a push to the default
branch of a project that allows this and its source matches. The worker only sends the tree id and
the hashes, which can't change later, and a job without a hash always runs.

Garimpo can't tell what a step without secrets does. These steps must have
`when.event = ["push"]` or declare a secret, or their pull request result is reused:

- a step that behaves differently on `main`, for example one that reads `GARIMPO_EVENT` or
  publishes with a credential of its worker;
- a step of a project with a cache that calls a script from the repository which leaves a `result`
  link of `nix build` in the checkout. On a push, garimpo publishes what such links point to.

The run page, the GitHub check and the MCP tool `get_run` say that a result was reused and name the
run it came from. A project can [turn this off](gitops-runbook.md#reuse-pull-request-results), and a
run that somebody starts by hand runs every job.

---

## 2. Layer 1: GitHub Repository Hardening

### Mandatory Policy

Every public repository owned by `lorenzolfm` with GitHub Actions enabled **must** configure:

- **Fork pull request workflows from outside collaborators:** `all_external_contributors` (*Settings -> Actions -> General -> Fork pull request workflows from outside collaborators -> Require approval for all outside collaborators*).
- **Workflow permissions (`GITHUB_TOKEN` default):** `read` (*Read repository contents and packages permissions*) and `can_approve_pull_request_reviews: false`.
- **No persistent self-hosted runners on public repos:** Never register an idle, always-polling self-hosted runner directly to a public repository. If an idle runner is attached to a public repo, approving a single fork PR immediately dispatches attacker-modified workflow YAML to it without passing through Layer 3.

### Empirical Baseline Audit (2026-12-12)

Running `./scripts/harden-public-repos.sh` in dry-run mode against `lorenzolfm` on 2026-12-12 found:

- **29 / 29** public non-fork, non-archived repositories (`elo`, `serialmint`, `garimpo`, `lune`, `nixos`, `wt`, and 23 others) are currently set to `first_time_contributors` (GitHub's default) and **must** be updated to `all_external_contributors`.
- **2 / 29** public repositories (`lorenzolfm/ansible` and `lorenzolfm/lorenzolfm`) currently have `default_workflow_permissions: write` and should be tightened to `read` (with explicit job-level `permissions:` where needed).

### Enforcement & Drift Detection Script

Use [`scripts/harden-public-repos.sh`](../scripts/harden-public-repos.sh) to audit and enforce `all_external_contributors` via the GitHub REST API (`PUT /repos/{owner}/{repo}/actions/permissions/fork-pr-contributor-approval`). The script is **idempotent** and **dry-run by default**.

```bash
# 1. Dry-run audit across all public non-fork, non-archived lorenzolfm repos
./scripts/harden-public-repos.sh

# 2. Apply to high-priority CI repos first
./scripts/harden-public-repos.sh \
  --repo elo --repo serialmint --repo garimpo \
  --repo lune --repo nixos --repo wt \
  --apply

# 3. Apply across ALL public lorenzolfm repos
./scripts/harden-public-repos.sh --apply

# 4. Scheduled CI / pre-flight drift check (exits 2 on any drift, 1 on error)
./scripts/harden-public-repos.sh --check

# 5. Machine-readable JSON report
./scripts/harden-public-repos.sh --json
```

> **Note:** Re-run `./scripts/harden-public-repos.sh --check` weekly (or whenever creating a new public repo) because newly created public GitHub repositories default back to `first_time_contributors`.

---

## 3. Layer 2: Standardized GitHub Actions Workflow Guardrails

> **Important:** Layer 2 controls **normal routing** so trusted same-repo runs use `homelab-2` while fork PRs automatically fall back to free GitHub-hosted `ubuntu-latest`. Because a pull request can modify `.github/workflows/*.yml`, Layer 2 is **never** relied upon as the sole security boundary — Layers 1 and 3 enforce the same invariant outside the workflow file.

### Canonical `runs-on` Routing Expression (Copy-Pasteable)

#### Why We Tighten the Baseline Predicate

The baseline routing rule is:
- `github.event_name != 'pull_request'` OR `github.event.pull_request.head.repo.full_name == github.repository`.

In production workflows, tighten this into an **explicit event allowlist** with a fail-closed same-repo check:

1. **Allowlist `github.event_name`** (`push`, `workflow_dispatch`, `schedule`, `pull_request`) instead of `!= 'pull_request'` — prevents accidental self-hosted routing if `pull_request_target`, `issue_comment`, or `workflow_run` is ever added.
2. **Compare `head.repo.full_name == github.repository`** (fail-closed) rather than `head.repo.fork != true` (which fails open if `head.repo` is `null` after fork deletion).
3. **Actor gating policy (`#204` / `#203`):** The original `github.actor == 'lorenzolfm' && github.triggering_actor == 'lorenzolfm' && github.event.pull_request.user.login == 'lorenzolfm'` gate was removed in [`#204`](https://github.com/lorenzolfm/garimpo/issues/204) so same-repo bot PRs use `homelab-2` instead of slow `ubuntu-latest` builds while `lorenzolfm` is the sole human contributor. [`#203`](https://github.com/lorenzolfm/garimpo/issues/203) tracks reintroducing a declared multi-contributor trust policy when other people gain push access.

#### Option A: Inline `runs-on` (Single-Job or Small Workflows)

```yaml
name: CI

on:
  push:
    branches: [main]
  pull_request:
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: ${{ github.workflow }}-${{ github.ref }}
  cancel-in-progress: ${{ github.event_name == 'pull_request' }}

jobs:
  check:
    timeout-minutes: 30
    runs-on: >-
      ${{
        (
          github.event_name == 'push' ||
          github.event_name == 'workflow_dispatch' ||
          github.event_name == 'schedule' ||
          (
            github.event_name == 'pull_request' &&
            github.event.pull_request.head.repo.full_name == github.repository
          )
        )
        && fromJSON('["self-hosted", "linux", "x64", "homelab-2"]')
        || fromJSON('["ubuntu-latest"]')
      }}
    steps:
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9b6834 # v4.2.2
      # ... build / check steps ...
```

#### Option B: Shared `select-runner` Gate Job (Multi-Job / Matrix Workflows)

For repositories with multiple jobs, compute the runner once on `ubuntu-latest` (or avoid repeating the expression across every job — note that even if an attacker edits this job in a fork PR, Layer 3 independently rejects the spawned `workflow_job`):

```yaml
jobs:
  select-runner:
    runs-on: ubuntu-latest
    timeout-minutes: 2
    outputs:
      runner: ${{ steps.decide.outputs.runner }}
      is_trusted: ${{ steps.decide.outputs.is_trusted }}
    steps:
      - id: decide
        shell: bash
        env:
          EVENT_NAME: ${{ github.event_name }}
          REPO: ${{ github.repository }}
          PR_HEAD_REPO: ${{ github.event.pull_request.head.repo.full_name }}
        run: |
          set -euo pipefail
          trusted=false
          case "${EVENT_NAME}" in
            push|workflow_dispatch|schedule)
              trusted=true
              ;;
            pull_request)
              if [[ -n "${REPO}" && "${PR_HEAD_REPO}" == "${REPO}" ]]; then
                trusted=true
              fi
              ;;
          esac

          if [[ "${trusted}" == "true" ]]; then
            echo 'runner=["self-hosted","linux","x64","homelab-2"]' >> "$GITHUB_OUTPUT"
            echo 'is_trusted=true' >> "$GITHUB_OUTPUT"
          else
            echo 'runner=["ubuntu-latest"]' >> "$GITHUB_OUTPUT"
            echo 'is_trusted=false' >> "$GITHUB_OUTPUT"
          fi

  build:
    needs: select-runner
    timeout-minutes: 30
    runs-on: ${{ fromJSON(needs.select-runner.outputs.runner) }}
    steps:
      - uses: actions/checkout@11bd71901bbe5b1630ceea73d27597364c9b6834 # v4.2.2
```

#### Option C: `if:` Guard for Self-Hosted-Only Jobs (No `ubuntu-latest` Fallback)

For a deployment that requires Homelab access, restrict the job to pushes to `main`.

```yaml
  deploy-homelab:
    timeout-minutes: 15
    if: >-
      github.event_name == 'push' &&
      github.ref == 'refs/heads/main'
    runs-on: [self-hosted, linux, x64, homelab-2]
```

For jobs safe to run on same-repo PRs, use the broader event allowlist below.

```yaml
    if: >-
      github.event_name == 'push' ||
      github.event_name == 'workflow_dispatch' ||
      github.event_name == 'schedule' ||
      (
        github.event_name == 'pull_request' &&
        github.event.pull_request.head.repo.full_name == github.repository
      )
```

### Mandatory Workflow Hygiene Rules

1. **Banned triggers on self-hosted jobs:** Never combine self-hosted runners with `pull_request_target`, `issue_comment`, `workflow_run`, `discussion`, or `discussion_comment`.
2. **Least-privilege `GITHUB_TOKEN`:** Declare top-level `permissions: { contents: read }` in every workflow; elevate per-job only when strictly required.
3. **Anti-DoS concurrency & timeouts:** Every workflow must set `concurrency:` with `cancel-in-progress: ${{ github.event_name == 'pull_request' }}` and an explicit `timeout-minutes:` (e.g., `15`–`30` min for PR checks).
4. **Pin third-party Actions by full commit SHA:** Pin external `uses:` references to 40-character commit SHAs (with a version comment), not mutable tags (`@v4`).
5. **Cache writes.** Keep PR jobs read-only on shared caches. Garimpo workers handle uploads
   under a live lease without a workflow login or push step.

---

## 4. Layer 3: Dispatcher & Webhook-Layer Enforcement (Defense in Depth)

Layer 3 enforces the trust policy **outside** the repository and **before** any self-hosted runner starts. Even if a fork PR modifies `.github/workflows/ci.yml` to request `runs-on: [self-hosted, homelab-2]` and someone accidentally clicks "Approve and run", the dispatcher rejects the job and never spawns a runner.

### Core Architectural Rule

- **Public repositories must use scale-to-zero JIT dispatch** (a webhook dispatcher calling `POST /repos/{owner}/{repo}/actions/runners/generate-jitconfig`, or a Nix-native Checks daemon such as `buildbot-nix` / `garimpo`).
- **Never attach idle persistent runners to public repositories.** Persistent runners bypass the dispatcher because GitHub immediately assigns any queued job matching their labels.

### 4.1 Validation Rules for a `workflow_job` JIT Webhook Spawner

> **Critical GitHub API Detail (Verified Empirically):** The `workflow_job` webhook payload **does not** contain `event`, `head_repository`, `actor`, or `triggering_actor`, and `workflow_job.pull_requests` is frequently `null` or `[]`. A dispatcher that checks only `payload.sender.login` is vulnerable to maintainer re-runs and approved fork PRs. The dispatcher **must** fetch the parent `workflow_run` from the GitHub API before making an allow/deny decision.

Every incoming webhook request must pass **all** checks below in order; any failure returns HTTP `200`/`202` (acknowledged, ignored) or `401`/`403` (auth failure) and **never** spawns a runner:

1. **Webhook authenticity & replay protection:**
   - Verify `X-Hub-Signature-256` against the GitHub App webhook secret using constant-time HMAC-SHA256 comparison. Reject invalid signatures with `401`.
   - Deduplicate `X-GitHub-Delivery` UUIDs in an in-memory TTL cache (e.g., 15 minutes) to prevent replay floods.
   - Require `X-GitHub-Event == "workflow_job"` and `payload.action == "queued"`.

2. **Repository & label allowlist:**
   - `payload.repository.owner.login == "lorenzolfm"`
   - `payload.repository.full_name` is in the dispatcher's explicit allowlist of opted-in repositories.
   - `payload.workflow_job.labels` contains the dispatcher's target label (e.g., `"homelab-2"`).

3. **Hydrate the authoritative parent `workflow_run`:**
   - Call `GET /repos/{owner}/{repo}/actions/runs/{workflow_job.run_id}` using the GitHub App installation token.
   - Fail closed on any API error or timeout.

4. **Fail-closed trust assertions on `workflow_run`:**
   - `workflow_run.repository.id == payload.repository.id`
   - `workflow_run.repository.owner.login == "lorenzolfm"`
   - `workflow_run.head_repository != null`
   - `workflow_run.head_repository.id == workflow_run.repository.id`
   - `workflow_run.head_repository.full_name == workflow_run.repository.full_name`
   - `workflow_run.head_sha == payload.workflow_job.head_sha`
   - `workflow_run.event` is in the strict allowlist: `{"push", "pull_request", "workflow_dispatch", "schedule"}`
   - *(Note: the earlier `lorenzolfm`-only `actor` / `triggering_actor` / `sender` gate was dropped in [`lorenzolfm/homelab#704`](https://github.com/lorenzolfm/homelab/issues/704) and [`#204`](https://github.com/lorenzolfm/garimpo/issues/204) so same-repo bot PRs can use `homelab-2`; [`#203`](https://github.com/lorenzolfm/garimpo/issues/203) tracks restoring a declared allowlist once other people contribute.)*

5. **Extra verification when `workflow_run.event == "pull_request"`:**
   - Resolve the associated PR(s) via `workflow_run.pull_requests` (or `GET /repos/{owner}/{repo}/commits/{head_sha}/pulls` if `pull_requests` is empty).
   - Require at least one matching open PR where:
     - `pr.head.repo != null` and `pr.head.repo.id == workflow_run.repository.id`
     - `pr.head.sha == workflow_run.head_sha`
   - Reject if no matching open same-repo PR exists.

6. **Mitigate the `generate-jitconfig` queued-job race condition:**
   - GitHub's `POST /repos/{owner}/{repo}/actions/runners/generate-jitconfig` creates a single-use runner scoped to `{owner}/{repo}` + its effective labels (`{"self-hosted", "linux", "x64", "homelab-2"}`), **not** bound to a specific `workflow_job.id`. Any queued job on `{owner}/{repo}` whose requested `labels` are a subset of the JIT runner's effective labels (for example `runs-on: self-hosted` or `runs-on: [self-hosted, homelab-2]`) can race and steal the runner.
   - **Critical subtlety — why checking only `status=queued` is NOT sufficient:** A multi-job `workflow_run` transitions to `status: "in_progress"` as soon as its first job (e.g., an `ubuntu-latest` job) starts, while a second job requesting `self-hosted` / `homelab-2` sits `queued` waiting for a runner. Checking only `status=queued` misses that queued job completely.
   - **Mandatory mitigation:** Before calling `generate-jitconfig`, query **all non-completed workflow runs** on `{owner}/{repo}` (`status` in `{"queued", "in_progress", "waiting", "requested", "pending"}`). For every run that fails the Step 4/5 trust assertions, fetch its jobs (`GET /repos/{owner}/{repo}/actions/runs/{run_id}/jobs?filter=latest`). If **any** non-completed job has missing/empty labels or labels that could match our JIT runner's effective labels (failing closed on any API error):
     1. Emit a high-severity audit log / alert,
     2. Optionally cancel the untrusted run via `POST /repos/{owner}/{repo}/actions/runs/{run_id}/cancel` (if the App holds `actions: write`), and
     3. **Refuse to spawn** any JIT runner for `{owner}/{repo}` until zero matching untrusted jobs remain.
   - **Residual TOCTOU window:** Because an untrusted job could theoretically enter `queued` between this API check and JIT runner pickup, Layer 3 **never replaces Layer 1** (`all_external_contributors`), which blocks untrusted fork PR runs from queuing in the first place.

7. **Anti-DoS rate & concurrency caps:**
   - Enforce a hard global pod cap on `homelab-2` (e.g., max `2`–`4` concurrent runner pods across all repos) and per-repo concurrency cap (e.g., max `2`).
   - Enforce a spawn rate limit (e.g., max `10` spawns/minute) and per-job `activeDeadlineSeconds` (e.g., `2400`s = 40 min).

8. **Single-use JIT spawn (zero long-lived credentials in the job pod):**
   - Dispatcher calls `POST /repos/{owner}/{repo}/actions/runners/generate-jitconfig` with `runner_group_id: 1`, unique `name`, and `labels: ["homelab-2"]`.
   - Dispatcher creates an ephemeral Kubernetes `Job` (`backoffLimit: 0`, `ttlSecondsAfterFinished: 300`) passing **only** the single-use `encoded_jit_config` via a per-job ephemeral Secret (with `ownerReferences` pointing to the `Job` so Kubernetes GC guarantees cleanup even if the dispatcher restarts). The runner reads `ACTIONS_RUNNER_INPUT_JITCONFIG` directly from its environment (`./run.sh` — **never** `--jitconfig` on argv, which leaks credentials into `/proc/1/cmdline`) and exits after one job.
   - The GitHub App private key and installation token **stay inside the dispatcher pod** and are never accessible to the runner pod.

#### Reference Pseudocode (Dispatcher Gate)

```python
import re

TRUSTED_OWNER = "lorenzolfm"
ALLOWED_EVENTS = frozenset({"push", "pull_request", "workflow_dispatch", "schedule"})
ACTIVE_RUN_STATUSES = ("queued", "in_progress", "waiting", "requested", "pending")
HEX_SHA_RE = re.compile(r"^[0-9a-f]{40}$")
ALLOWED_REPOS = frozenset({
    "lorenzolfm/elo",
    "lorenzolfm/serialmint",
    "lorenzolfm/garimpo",
    "lorenzolfm/lune",
    "lorenzolfm/nixos",
    "lorenzolfm/wt",
    "lorenzolfm/homelab",
    "lorenzolfm/scaffold",
    "lorenzolfm/pg-state-machine",
})
REQUIRED_LABEL = "homelab-2"
# GitHub automatically attaches default labels ("self-hosted", "linux", "x64")
# alongside custom labels when registering a Linux x64 JIT runner.
RUNNER_EFFECTIVE_LABELS = frozenset({"self-hosted", "linux", "x64", REQUIRED_LABEL.lower()})


def is_valid_sha(value: object) -> bool:
    return isinstance(value, str) and bool(HEX_SHA_RE.match(value))


def job_could_match_runner(job_labels: object) -> bool:
    # Fail closed if labels are missing, malformed, or empty.
    if not isinstance(job_labels, list) or not job_labels:
        return True
    normalized = {lbl.lower() for lbl in job_labels if isinstance(lbl, str)}
    if len(normalized) != len(job_labels):
        return True
    # A job can claim our JIT runner if its required labels are a subset of the
    # runner's effective labels, or if it explicitly targets self-hosted / our label.
    return (
        normalized.issubset(RUNNER_EFFECTIVE_LABELS)
        or "self-hosted" in normalized
        or REQUIRED_LABEL.lower() in normalized
    )


def is_trusted_run(run: dict, repo_id: int, expected_sha: str, gh_client) -> tuple[bool, str]:
    if not isinstance(repo_id, int) or repo_id <= 0:
        return False, "invalid repo_id"
    if not is_valid_sha(expected_sha):
        return False, "invalid expected_sha"

    repo = run.get("repository") or {}
    head_repo = run.get("head_repository")
    event = run.get("event")

    if repo.get("id") != repo_id or (repo.get("owner") or {}).get("login") != TRUSTED_OWNER:
        return False, "repository mismatch"
    if not head_repo or head_repo.get("id") != repo_id:
        return False, "fork or missing head_repository"
    if head_repo.get("full_name") != repo.get("full_name"):
        return False, "head_repository full_name mismatch"
    if run.get("head_sha") != expected_sha:
        return False, "head_sha mismatch"
    if event not in ALLOWED_EVENTS:
        return False, f"disallowed event: {event}"

    if event == "pull_request":
        prs = gh_client.get_prs_for_commit(repo["full_name"], expected_sha)
        matching = [
            pr for pr in prs
            if pr.get("state") == "open"
            and ((pr.get("base") or {}).get("repo") or {}).get("id") == repo_id
            and ((pr.get("head") or {}).get("repo") or {}).get("id") == repo_id
            and (pr.get("head") or {}).get("sha") == expected_sha
        ]
        if not matching:
            return False, "no matching open same-repo PR for head_sha"

    return True, "ok"


def handle_workflow_job_webhook(headers: dict, raw_body: bytes, payload: dict, gh_client):
    verify_hmac_sha256(headers["X-Hub-Signature-256"], raw_body)  # raises on mismatch
    reject_if_seen_delivery(headers["X-GitHub-Delivery"])

    if headers.get("X-GitHub-Event") != "workflow_job":
        return "ignored: event"
    if payload.get("action") != "queued":
        return "ignored: action"

    repo = payload.get("repository") or {}
    job = payload.get("workflow_job") or {}
    repo_id = repo.get("id")
    repo_full_name = repo.get("full_name")
    job_head_sha = job.get("head_sha")

    if repo_full_name not in ALLOWED_REPOS:
        return "denied: repo not allowlisted"
    if REQUIRED_LABEL not in (job.get("labels") or []):
        return "ignored: label not matched"
    if not isinstance(repo_id, int) or repo_id <= 0 or not is_valid_sha(job_head_sha):
        return "denied: invalid repository id or head_sha"

    run = gh_client.get_workflow_run(repo_full_name, job["run_id"])
    ok, reason = is_trusted_run(run, repo_id, job_head_sha, gh_client)
    if not ok:
        return f"denied: {reason}"

    # Race-condition check: inspect ALL non-completed runs (not just status=queued,
    # since a multi-job run transitions to in_progress as soon as its first job starts).
    for active_run in gh_client.list_runs_by_statuses(repo_full_name, ACTIVE_RUN_STATUSES):
        r_sha = active_run.get("head_sha")
        r_ok, r_reason = is_trusted_run(active_run, repo_id, r_sha, gh_client)
        if r_ok:
            continue
        for active_job in gh_client.list_run_jobs(repo_full_name, active_run["id"]):
            if active_job.get("status") != "completed" and job_could_match_runner(active_job.get("labels")):
                log_security_alert(repo_full_name, active_run["id"], active_job.get("id"), r_reason)
                return f"denied: untrusted active job {active_job.get('id')} in run {active_run['id']} ({r_reason})"

    enforce_concurrency_and_rate_limits(repo_full_name)
    jit_config = gh_client.generate_jitconfig(repo_full_name, labels=[REQUIRED_LABEL])
    spawn_ephemeral_k8s_job(repo_full_name, job["id"], jit_config)
    return "spawned"
```

### 4.2 Validation Rules for Nix-Native CI (`buildbot-nix` / Custom Checks Daemon)

If Issue #6 adopts `buildbot-nix` or a custom `nix-fast-build` GitHub Checks daemon instead of GitHub Actions runners for Nix flake checks, the security posture is **structurally stronger**:
- No `.github/workflows/*.yml` is evaluated or trusted on self-hosted infra.
- There is no label-matching race condition — the daemon checks out the exact verified `head_sha` directly.

Apply the same fail-closed webhook rules before queuing any build:
- Verify `X-Hub-Signature-256` and allowlisted `repository.full_name`.
- On `push`: require the repository is in `ALLOWED_REPOS` (once other contributors exist, enforce a declared actor allowlist per `#203`).
- On `pull_request`: require `action in {"opened", "synchronize", "reopened"}`, `pull_request.head.repo != null`, and `pull_request.head.repo.id == repository.id`.
- For `buildbot-nix`: disable `build_pull_requests` for untrusted/fork PRs (or enforce a custom GitHub webhook filter / `change_filter` that rejects any change where `head_repo != base_repo`).

---

## 5. Layer 4: Runtime Isolation on `homelab-2`

### Audit of Existing `homelab/apps/github-runner` Manifests (2026-12-12)

Inspecting `lorenzolfm/homelab`'s current `apps/github-runner/app.yaml` and `apps/github-runner/netpol.yaml` shows a solid baseline with **three specific gaps** that must be closed in [`lorenzolfm/homelab#520`](https://github.com/lorenzolfm/homelab/issues/520) before expanding runners to public repos:

| Control | Current State in `homelab` | Target Hardened State |
|---|---|---|
| Non-root & dropped caps | `runAsNonRoot: true` (`1001:1001`), `allowPrivilegeEscalation: false`, `capabilities.drop: ["ALL"]`, `seccompProfile: RuntimeDefault` | **Keep** (mandatory). |
| ServiceAccount token | `automountServiceAccountToken: false` | **Keep** (mandatory — no k8s API access). |
| **Gap 1: Runner PAT in job container** | `github-runner-pat` mounted at `/secrets/token` (mode `0440`, GID `1001`) **directly inside the runner container** where CI jobs run. Any job can `cat /secrets/token`. | **Fix:** Remove `github-runner-pat` from the runner pod entirely; use a separate JIT webhook dispatcher calling `generate-jitconfig` (short-lived single-use config only). Never mount PATs or App private keys in a job container. |
| **Gap 2** | Incomplete egress exclusions | [Restrict runner egress][runner-egress] |
| **Gap 3: Persistent runner loop & missing hard job cap** | `Deployment` with `while true` loop registered directly to `lorenzolfm/homelab`; no `PriorityClass` or `activeDeadlineSeconds`. | **Fix:** Ephemeral Kubernetes `Job` per JIT dispatch (`backoffLimit: 0`, `activeDeadlineSeconds: 2400`, lower `PriorityClass` than core homelab workloads, bounded `ephemeral-storage` and `emptyDir.sizeLimit`). |

For gap 2, `netpol.yaml` blocks `10.244.0.0/16`, `10.96.0.0/12` and `10.0.1.0/24`.
Other private subnets, Tailscale CGNAT and link-local addresses remain reachable on TCP 443.
Exclude all RFC1918, CGNAT, link-local and loopback ranges from public HTTPS egress.
Use matching pod selectors for cache egress and ingress on TCP 8083. Port 8082 serves MCP.

### Prohibited Mounts & Secrets

Runner pods on `homelab-2` **must never** have access to:
- `sops` / `age` decryption keys or SealedSecrets controller keys
- Host SSH keys (`~/.ssh`, `/etc/ssh`)
- Any `kubeconfig` or mounted Kubernetes ServiceAccount token (`automountServiceAccountToken: false`)
- Tailscale auth keys, admin API tokens, or host `/var/run/tailscale/tailscaled.sock`
- Container runtime sockets (`/var/run/docker.sock`, `/run/containerd/containerd.sock`)
- Long-lived GitHub PATs or GitHub App private keys
- Host root filesystem paths (`/`, `/etc`, `/var`, `/home`) — only dedicated runner volumes (`_work` `emptyDir`, isolated Nix store PVC/path)
- Cache signing keys or persistent cache write tokens

### Hardened Ephemeral Runner Pod Spec (Target for `homelab#520`)

```yaml
apiVersion: batch/v1
kind: Job
metadata:
  name: github-runner-jit-<job-id>
  namespace: default
  labels:
    app: github-runner
spec:
  backoffLimit: 0
  activeDeadlineSeconds: 2400 # Hard 40m anti-DoS cap
  ttlSecondsAfterFinished: 300
  template:
    metadata:
      labels:
        app: github-runner
    spec:
      restartPolicy: Never
      nodeSelector:
        kubernetes.io/hostname: homelab-2
      priorityClassName: ci-runner-low # Lower priority than Garimpo, Postgres, Bitcoin/LND, Immich
      automountServiceAccountToken: false
      hostNetwork: false
      hostPID: false
      hostIPC: false
      enableServiceLinks: false
      securityContext:
        runAsNonRoot: true
        runAsUser: 1001
        runAsGroup: 1001
        fsGroup: 1001
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: runner
          image: docker.io/lorenzolfm/actions-runner:<pinned-tag>@sha256:<digest>
          securityContext:
            runAsNonRoot: true
            allowPrivilegeEscalation: false
            capabilities:
              drop: ["ALL"]
          env:
            - name: ACTIONS_RUNNER_INPUT_JITCONFIG
              valueFrom:
                secretKeyRef:
                  name: runner-jit-<job-id> # Single-use JIT config with ownerReferences -> Job
                  key: jitconfig
          # actions/runner reads ACTIONS_RUNNER_INPUT_JITCONFIG directly from env and strips
          # ACTIONS_RUNNER_INPUT_* before spawning job steps. Never pass --jitconfig on argv,
          # as command-line arguments are readable by child steps via /proc/1/cmdline.
          command: ["./run.sh"]
          resources:
            requests:
              cpu: "1"
              memory: 2Gi
              ephemeral-storage: 2Gi
            limits:
              cpu: "6"       # Tune per homelab#520 audit; leave headroom for core services
              memory: 12Gi
              ephemeral-storage: 16Gi
          volumeMounts:
            - name: work
              mountPath: /home/runner/_work
            - name: tmp
              mountPath: /tmp
            # Optional warm Nix store: for >=2 concurrent pods, connect to a dedicated
            # multi-user nix-daemon Unix socket (runner UID NOT in trusted-users) instead of
            # directly mounting one writable /nix PVC across pods (concurrent single-user
            # writes corrupt /nix/var/nix/db/db.sqlite). A direct PVC mount is safe ONLY with
            # a per-slot PVC or single-job concurrency.
            - name: nix-store
              mountPath: /nix
      volumes:
        - name: work
          emptyDir:
            sizeLimit: 10Gi
        - name: tmp
          emptyDir:
            sizeLimit: 4Gi
        - name: nix-store
          persistentVolumeClaim:
            claimName: github-runner-nix-store-<slot> # Or mount nix-daemon socket for concurrent pods
```

> **Note on `ACTIONS_RUNNER_INPUT_JITCONFIG`:** Pass the JIT config via `ACTIONS_RUNNER_INPUT_JITCONFIG` and execute `./run.sh` directly — **do not** pass `--jitconfig "${jit}"` on the command line, which exposes the credential payload in `/proc/1/cmdline` (`ps`) to every job step. `actions/runner` consumes `ACTIONS_RUNNER_INPUT_JITCONFIG` at startup and strips `ACTIONS_RUNNER_INPUT_*` before spawning job steps. Set `ownerReferences` on the per-job `Secret` pointing to the `Job` so Kubernetes garbage collection removes it automatically with `ttlSecondsAfterFinished`.

### Hardened Calico `NetworkPolicy` Manifests

`homelab` runs Calico, which enforces standard Kubernetes `NetworkPolicy` on post-DNAT pod IPs.

#### 1. `apps/github-runner/netpol.yaml`

Restricts the runner to **zero ingress** and egress to **only**:
- In-cluster CoreDNS (`kube-system` / `kube-dns` port `53`)
- In-cluster LAN Garimpo (`default` / `app: garimpo` TCP `8083`)
- Public internet HTTPS (TCP `443`), explicitly blocking all RFC1918 private networks, Tailscale CGNAT (`100.64.0.0/10`), link-local (`169.254.0.0/16`), and loopback (`127.0.0.0/8`).

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: github-runner-allow
  namespace: default
  labels:
    app: github-runner
spec:
  podSelector:
    matchLabels:
      app: github-runner
  policyTypes:
    - Ingress
    - Egress
  # Empty ingress = deny all inbound traffic to runner pods.
  egress:
    # 1. Cluster DNS
    - to:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: kube-system
          podSelector:
            matchLabels:
              k8s-app: kube-dns
      ports:
        - protocol: UDP
          port: 53
        - protocol: TCP
          port: 53
    # 2. In-cluster LAN Garimpo binary cache (no WAN / Tailscale hop)
    - to:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: default
          podSelector:
            matchLabels:
              app: garimpo
      ports:
        - protocol: TCP
          port: 8083
    # 3. Public HTTPS only (GitHub API/Actions, cache.nixos.org, crates.io, etc.)
    - to:
        - ipBlock:
            cidr: 0.0.0.0/0
            except:
              - 10.0.0.0/8       # RFC1918 (includes cluster pods 10.244.0.0/16, services 10.96.0.0/12, LAN 10.0.1.0/24)
              - 172.16.0.0/12    # RFC1918
              - 192.168.0.0/16   # RFC1918
              - 100.64.0.0/10    # Tailscale CGNAT (blocks tailnet lateral movement)
              - 169.254.0.0/16   # Link-local / metadata
              - 127.0.0.0/8      # Loopback
      ports:
        - protocol: TCP
          port: 443
```

#### 2. Required Matching Ingress Rule on `apps/garimpo/netpol.yaml`

If the runner hosts its Nix daemon, permit it to read only the cache listener on
the Garimpo pods. Adjust the selector for a separate daemon deployment.

```yaml
    - from:
        - namespaceSelector:
            matchLabels:
              kubernetes.io/metadata.name: default
          podSelector:
            matchLabels:
              app: github-runner
      ports:
        - protocol: TCP
          port: 8083
```

#### Optional Layer-7 Egress Allowlist Proxy (Strict GitHub-Only Egress)

Standard Kubernetes `NetworkPolicy` (and Calico OSS) filters by IP/CIDR, not DNS FQDN, and GitHub Actions uses broad Azure/GitHub IP ranges (`GET https://api.github.com/meta` -> `actions`, `api`, `git`). If strict domain-level egress restriction (blocking arbitrary public HTTPS exfiltration) is desired in the future:
1. Run a tiny dedicated egress HTTP `CONNECT` proxy pod (e.g., Squid or Envoy) in `default` with an explicit domain allowlist:
   - `github.com`, `api.github.com`, `*.github.com`, `*.githubusercontent.com`, `*.actions.githubusercontent.com`, `pipelines.actions.githubusercontent.com`
   - `cache.nixos.org`, `channels.nixos.org`
   - `crates.io`, `index.crates.io`, `static.crates.io`
2. Change `github-runner-allow` egress rule #3 from `0.0.0.0/0:443` to only `podSelector: app=ci-egress-proxy` TCP `3128`, and set `HTTPS_PROXY=http://ci-egress-proxy.default.svc.cluster.local:3128` + `NO_PROXY=garimpo.default.svc.cluster.local,.svc.cluster.local`.

### Persistent `/nix/store` Isolation Rules

A shared persistent `/nix/store` on `homelab-2` (Issue #5) is the key performance lever for 1–3 min Nix/Rust builds, and introduces specific security requirements:
- **Valid ONLY under the strict same-repo-only invariant** (while only `lorenzolfm` and repo-authorized apps can push branches; see [`#203`](https://github.com/lorenzolfm/garimpo/issues/203) and [`#204`](https://github.com/lorenzolfm/garimpo/issues/204)). A shared writable `/nix/store` must **never** be attached to untrusted fork/third-party builds (where a malicious build could fill the PVC or leave bogus GC roots).
- **Never share a direct writable `/nix` PVC across concurrent single-user runner pods:** Concurrent direct writers corrupt `/nix/var/nix/db/db.sqlite`. For concurrent runner pods (`2–4` pods), connect to a dedicated multi-user `nix-daemon` Unix socket (with runner UID **excluded** from `trusted-users`); otherwise use one isolated PVC per runner slot or serialize to 1 pod per PVC.
- **Never grant Nix `trusted-users` to the runner UID** if connecting to a multi-user `nix-daemon` socket (`trusted-users` allows passing arbitrary `substituters`, `post-build-hook`, or disabling sandboxing, which is equivalent to root on the Nix daemon host).
- **Keep `sandbox = true`** (or isolated single-user PVC per runner pool with regular `nix-collect-garbage --delete-older-than` and PVC quota caps) and schedule periodic GC so `/mnt/data` NVMe cannot be exhausted.
- **No cross-job workspace state:** `_work` and `/tmp` must always be fresh per-job `emptyDir` mounts, never persistent volumes.

---

## 6. Layer 5: Evaluation of Ephemeral MicroVM Isolation (Future Third-Party PRs)

If we ever decide to run **third-party / fork PRs** on self-hosted hardware (for example, to give external contributors fast CI or to support an open-source community repo without relying on `ubuntu-latest`), Kubernetes pod isolation alone is **not sufficient** because all pods share the `homelab-2` host Linux kernel, and a shared writable `/nix/store` or `nix-daemon` cannot safely serve untrusted builds.

### Candidate Comparison

| Isolation Model | Security Boundary | Warm `/nix/store` Sharing | Cold Boot Latency | Operational Complexity on `homelab-2` | Safe for Untrusted Fork PRs? |
|---|---|---|---|---|---|
| **Hardened k8s Pod + Calico `NetworkPolicy` (Current Target)** | Linux namespaces, cgroups, seccomp, non-root (shared host kernel) | Persistent PVC or `nix-daemon` (read-write) | ~1–3s | **Low** (fits existing k3s/Calico/ArgoCD stack) | **No** (kernel escape & shared store risks) |
| **gVisor (`runsc` RuntimeClass)** | User-space syscall interception kernel (Go) | Bind/PVC (slow syscall overhead on heavy `rustc`/Nix I/O) | ~0.5–1s | **Medium** (k8s RuntimeClass; significant compile-time slowdown on `cargo`/`nix`) | Partial (heavy Rust/Nix I/O penalty makes it unattractive for CI) |
| **Kata Containers (Cloud Hypervisor / Firecracker)** | Hardware-virtualized KVM microVM per k8s Pod | Read-only host `/nix/store` via `virtiofs` + per-pod ephemeral overlayfs | ~0.5–2s | **Medium-High** (requires KVM passthrough + Kata `RuntimeClass` + containerd config on `homelab-2`) | **Yes** (with strict egress proxy + zero secrets) |
| **Firecracker / `microvm.nix` (Dedicated Runner Host/Daemon)** | Hardware-virtualized KVM microVM per job (minimal VMM attack surface) | Native `microvm.nix` read-only `virtiofs` `/nix/store` + ephemeral tmpfs/ext4 upper overlay | ~125–500ms | **High** (separate NixOS/KVM runner daemon outside k8s, TAP + nftables egress proxy, custom lifecycle) | **Yes** (gold standard for Nix-native untrusted CI) |

### Deep-Dive: Firecracker / `microvm.nix` with Read-Only `/nix/store`

`homelab-2` is bare-metal amd64 Intel i7 (supports Intel VT-x / `/dev/kvm`), making hardware-virtualized microVMs technically viable without nested virtualization:

1. **Read-only shared `/nix/store` via `virtiofs`:**
   - The host mounts `/nix/store` into each ephemeral microVM read-only via `virtiofsd`.
   - Inside the guest, an `overlayfs` combines the read-only host `/nix/store` (lowerdir) with a per-job ephemeral writable disk/tmpfs (upperdir).
   - **Result:** Jobs immediately benefit from hundreds of GB of warm cached toolchains and crate dependencies at near-native NVMe speed, while the guest has **zero ability to modify or poison the host `/nix/store`**.
2. **Ephemeral lifecycle & blast-radius containment:**
   - Each job boots a fresh minimal NixOS microVM (~125–500ms on Firecracker / Cloud Hypervisor), runs exactly one CI job, and is destroyed immediately on exit along with its overlay disk.
   - A kernel exploit inside the guest compromises only the disposable guest kernel, not `homelab-2`.
3. **Network & secret boundaries:**
   - Each microVM attaches to an isolated TAP device on the host with an `nftables` policy allowing **only** a host-side HTTP `CONNECT` allowlist proxy (GitHub + `cache.nixos.org` + `crates.io`) and read-only Garimpo cache (`GET` only, no `PUT`/JWT).
   - Zero secrets injected into untrusted fork jobs.
4. **Operational tradeoffs:**
   - Running `microvm.nix` directly on `homelab-2` sits outside the existing k8s/ArgoCD deployment pipeline (or requires integrating Kata Containers into k8s containerd on `homelab-2`).
   - Discard untrusted build outputs on teardown. Never publish them to a shared cache.

### Decision

- **Now (Phases 1–2):** **Do not** introduce microVMs yet. Enforce **Layers 1–4** strictly so only same-repo runs (no forks) touch `homelab-2`, while all fork PRs fall back cleanly to free GitHub-hosted `ubuntu-latest`. This captures 100% of the speed and `$0/mo` cost wins without microVM operational overhead.
- **Future Trigger:** Ephemeral microVM isolation (`microvm.nix` + Firecracker/Cloud Hypervisor or Kata Containers with read-only `virtiofs` `/nix/store`, egress allowlist proxy, and zero secrets) is a **hard, non-negotiable prerequisite** before ever allowing fork or untrusted third-party PRs on any self-hosted runner.

---

## 7. Rollout & Verification Checklist

- [x] **Layer 1 (Immediate):** Run `./scripts/harden-public-repos.sh --apply` to switch all 29 public `lorenzolfm` repos from `first_time_contributors` to `all_external_contributors` (applied & verified with `--check` on 2026-12-12: `total=29 ok=29 drifted=0 errors=0`).
- [ ] **Layer 1 (Bonus hygiene):** Tighten `default_workflow_permissions` from `write` to `read` on `lorenzolfm/ansible` and `lorenzolfm/lorenzolfm`.
- [ ] **Layer 1 (Ongoing):** Add a weekly scheduled drift check running `./scripts/harden-public-repos.sh --check` (or run it whenever creating a new public repo).
- [ ] **Layer 2 (Per-repo rollout):** Adopt the canonical `runs-on` fallback snippet (Section 3) in `elo`, `serialmint`, `garimpo`, `lune`, `nixos`, and `wt` before enabling self-hosted runners on any public repo.
- [ ] **Layer 3 (`homelab#520` / Issue #5 & #6):** Implement the scale-to-zero JIT webhook dispatcher (or `buildbot-nix`/Checks daemon) with all fail-closed `workflow_run` checks and queued-job race protection. Confirm **zero** persistent runners are attached to public repos.
- [ ] **Layer 4 (`homelab#520`):**
  - [ ] Remove `/secrets/token` PAT mount from the runner container.
  - [ ] In `apps/github-runner/netpol.yaml`, exclude RFC1918, `100.64.0.0/10`, `169.254.0.0/16`
        and loopback from HTTPS egress. Allow cache traffic to Garimpo on TCP 8083.
  - [ ] Update `apps/garimpo/netpol.yaml` with matching `github-runner` ingress on `:8083`.
  - [ ] Add `PriorityClass`, `activeDeadlineSeconds`, and bounded `ephemeral-storage` / `emptyDir.sizeLimit`.
  - [ ] From a test runner pod, verify DNS and access to `https://api.github.com` and
        `http://garimpo.default.svc.cluster.local:8083/cache/main/nix-cache-info`.
        Verify that connections to `10.0.1.0/24`, `100.64.0.0/10`, Postgres on TCP 5432 and the
        Kubernetes API on TCP 443 are **blocked**.
- [ ] **Layer 5 (Deferred):** Revisit `microvm.nix` / Firecracker or Kata Containers only if we decide to allow third-party/fork PRs on self-hosted hardware.
