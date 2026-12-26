# Prepare Commands

A deploy step waits until every check has passed, and only then builds what it deploys. This
document specifies the **prepare command**
([#703](https://github.com/lorenzolfm/garimpo/issues/703)): a step with secrets can name a command
that the deploy worker runs while the checks still run. The deploy then finds its build in the
worker's Nix store.

## Problem

garimpo's deploy took 8 to 12 minutes for a push that changed Rust, and about 2 minutes for one that
didn't (30 deploys on 2026-12-24 and 2026-12-25). The difference is the build. During the 3 to 17
minutes of checks before it, the deploy worker did nothing.

The deploy worker can't take the build from CI. Ordinary workers run code from pull requests, so
nothing that they build may reach a deploy ([why](../security-policy.md#project-secrets)). It has to
build everything itself, but it doesn't have to wait for the checks to do so.

## Rules

1. The prepare command gets no secrets, and garimpo gives it nothing to publish with. The step still
   waits for everything in its `needs`, and it alone gets the secrets.
2. A prepare command runs only for a push to the project's default branch, never for a pull request.
3. The deploy worker still runs one thing at a time. It reads no CI cache for a prepare command.
4. A real deploy never waits for the prepare command of another commit. The worker stops that
   command.
5. A prepare command that no longer has a deploy to prepare is stopped.
6. A prepare command can't fail the run. If it fails, the step builds as it did before, and the
   step's log says why.

## Declaring One

A step with secrets names its prepare command in its `env`:

```toml
[[steps]]
name = "deploy"
secrets = ["DEPLOY_TOKEN"]
command = ["nix", "run", ".#deploy"]
env = { GARIMPO_PREPARE = "nix build --no-link --print-build-logs .#deploy" }
```

- The worker splits the value at spaces and runs the words as a program and its arguments, without a
  shell. The configuration is invalid if the value has a quote, `\`, `$`, a backtick, `|`, `&`, `;`,
  `<` or `>`, because those would not do what they do in a shell.
- The configuration is also invalid if the step lists no secrets. Other steps don't run on a deploy
  worker, so there is no idle worker to prepare them on.
- The command runs with the step's `env`, `sandbox` and `timeout_secs`, in a fresh checkout of the
  commit. It gets no secrets, artifacts or shared cache directory, and its annotations and JUnit
  reports are ignored.

It is a variable and not a key of its own because each worker rejects keys that it doesn't know. The
workers that evaluate a commit are older than the commit, so a new key in garimpo's `ci.toml` would
fail the pull request that adds it. `GARIMPO_SKIP_IF_NEWER_READY` opts in the same way.

## Who Decides What

A prepare command is not a job. It has no row in `jobs`, no lease, no Check Run and no state in the
run. The server says which deploys may be prepared, and the deploy worker decides when.

```text
evaluation     marks the deploy's job with "prepare": true
deploy worker  asks for a job           -> LeaseJob
server         has none that is ready   -> no assignment, and the deploys that may be prepared
deploy worker  picks the first one      -> GetPrepare(job id)
server         checks again             -> commit, project and clone token; no secrets
deploy worker  runs the command alone, and keeps asking for a job
```

### The server

`LeaseJobResponse.prepares` lists up to 8 jobs, the oldest run first. The server sends it to a
deploy worker whenever it has no job for it. A job is on the list if all of these hold:

- It is a queued `ci.toml` step with secrets, and its `spec_json` has `"prepare": true`.
- Its run is a push to the project's default branch, and may receive every secret that the step
  lists. This is the rule that decides whether the deploy itself reaches the worker.
- The worker could lease it: architecture, labels and whose code the worker accepts. A paused worker
  gets an empty list, so it stops what it prepares.
- The project is enabled, and no newer commit is about to [replace the
  step](../../README.md#onboarding-a-repository).

When a check fails, the server cancels the deploy in the same transaction, so it leaves the list. So
does the deploy of a cancelled run, and one that another worker leased.

`GetPrepare` applies the same conditions again and answers `NOT_FOUND` if one no longer holds. The
answer has no field for secrets, caches or registered machines.

### The deploy worker

After each answer without a job, every 2 seconds, the worker looks at the list:

- It stops a running prepare command whose job is not on the list.
- If it runs nothing, it starts the first job on the list that it has not prepared yet.

It keeps asking for a job while a prepare command runs. When it gets one:

| The job is | The worker |
| --- | --- |
| The deploy of another commit or project | Stops the prepare command, waits until its processes are gone, then starts the job |
| The deploy that is being prepared | Waits for the prepare command to end, then starts the job |

Waiting in the second case is not slower than stopping. The step would build the same derivations,
and Nix discards one that is stopped half way. The wait ends when the command does, and
`timeout_secs` limits it.

A prepare command that another deploy stopped starts again after that deploy. What it finished is
still in the Nix store. The worker runs any other prepare command once, apart from [network
retries](../worker.md#network-failures).

The worker checks each answer before it runs anything: the job that it asked for, a push without a
pull request, the project's default branch, and a `ci.toml` step with secrets. It reads the command
from `ci.toml` in the commit, not from the server.

A worker that shuts down or drains stops the prepare command at once, and so does a gate that stops
running jobs. A gate that only blocks new leases lets the command go on, like any running job. The
worker asks for no jobs meanwhile, so it notices only afterwards that the deploy no longer waits.

### Running alone

The prepare command uses the [isolation of steps with
secrets](../worker.md#isolation-between-steps). The worker kills what earlier jobs left, makes a
fresh checkout and a cache directory of its own, and afterwards kills what the command left and
deletes both. The worker starts nothing of the deploy, not even its `git fetch`, before that is
done. If a process survives or the worker's own code for the command panics, the worker stops.

A prepare command can't get [flake inputs from garimpo](../worker.md#flake-inputs-of-a-deploy),
because that needs the lease of a running deploy. It uses the inputs in its store, then their
source.

### The log

The worker keeps the last 256 KiB of the command's output in memory. The deploy's log starts with
that output, followed by a line that says how the command went:

```text
[garimpo-worker] this step's prepare command passed after 5m 12s: `nix build …` passed in 5m 03s.
[garimpo-worker] this step's prepare command failed after 1m 02s, so the step builds everything itself: …
[garimpo-worker] this step's prepare command was stopped after 40s, so the step builds the rest itself: …
[garimpo-worker] this step's prepare command did not run on this worker before the step was ready, so …
```

The server records nothing, so a prepare command in progress shows only in the worker's own log. If
the worker restarts, it forgets the outcome and runs the command again if the deploy is still
waiting.

## What Doesn't Change

- **The run's state.** The deploy is `queued` until its needs pass. No other job can need the
  prepare command.
- **Secrets.** The step gets them at its lease, as before.
- **Deploy gates.** A step with secrets still needs [every other
  job](../../README.md#onboarding-a-repository), and a prepare command is not a job.

## When It Can Start

The server learns a run's steps from its evaluation, so a prepare command starts after `nix-eval`
and not with the run. Eight pushes to garimpo's `main` on 2026-12-25 took 24 to 45 seconds to
evaluate, and one of them 273 seconds.

## Alternatives

- **A job in the run.** The prepare command would have a row, a Check Run and a log of its own while
  it runs. Every rule about jobs would need an exception: it must not fail or hold up the run, it
  must not count as a deploy, a real deploy must take its worker, and a rerun must know when to
  repeat it. An older deploy worker would also lease it, refuse it and exit.
- **A separate step in `ci.toml` without secrets.** It would run on an ordinary worker, whose Nix
  store the deploy can't use.
- **Building before the evaluation.** The worker would check out each push of every project to find
  out whether it has a prepare command, to start less than a minute earlier.
- **Stopping the deploy's own prepare command when the deploy is ready.** Nix would throw away the
  derivation in progress, which for garimpo is the server's compilation.

## Upgrading

Any order works. An older server sends no list, and an older deploy worker ignores it. Until the
workers that evaluate are new, they don't mark the job, and the deploy builds everything itself.
