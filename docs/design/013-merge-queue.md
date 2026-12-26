# Merge Queue

A **merge queue** is one line per project. Pull requests that are ready to land wait in it,
whichever machine they come from. garimpo takes up to 4 of them, has them tested together with one
CI run, and they land together.

This is a proposal ([#705](https://github.com/lorenzolfm/garimpo/issues/705)). Only
[the rules](#the-rules-in-code) and [the tables](#what-postgres-enforces) are built, and nothing
uses them yet.

## Decisions for the Owner

| # | Question | Recommended | The alternative |
| --- | --- | --- | --- |
| 1 | [Who lands a batch?](#three-ways-to-land) | **A client**, with the GitHub login it already has. garimpo needs no new permission | garimpo itself. It works while every client is off, but garimpo could then push to `main` |
| 2 | What does `main` get from a batch? | **One squash commit.** Every commit on `main` was tested, and no ruleset changes | One commit per pull request. Easier to revert one, but only the last of them was tested. Each ruleset must allow rebase merges |
| 3 | Which project goes first? | **garimpo.** It had 131 landings from 21 to 25 December, and lune had 119 | lune, or one with less traffic |

Steps 1 to 5 [below](#implementation-steps) need none of these answers.

With the recommended answers to 1 and 2, the pull requests of a batch show as **Closed** on GitHub,
with a link to the one that landed them. lune's batches do this today.

## Problem

A branch must be up to date with `main` to merge. So each merge sends every other pull request back
to rebase and run CI again. In four days, 187 of 279 landings needed two or more runs.

What exists doesn't solve it:

| | What it does | What is missing |
| --- | --- | --- |
| lune | Stacks up to 4 pull requests on the branch of the first, tests them once and lands them as `Land batch: #1, #2` | It sees only the flows of one machine. Two machines still send each other back |
| GitHub's merge queue | Keeps one line per branch | The repository must belong to an organization. Also, [it runs CI for each pull request][gh-queue]: a group shares the merge, not the build |

[gh-queue]: https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue

## The Flow

```text
 Join ───▶ Wait ───▶ Build ───▶ Test ────▶ Land ──────▶ Clean up
 any       in one    a client   one CI     a client     the other pull
 client    line      combines   run for    merges       requests are closed
             ▲       up to 4    them all   the batch    with a link
             │                     │ red
             │                     ▼
             └─ those behind it ─ Search ──▶ one leaves the line
                                  at most 2 more runs
```

| Word | Meaning |
| --- | --- |
| **Line** | The waiting pull requests of one project, in order. It lands on the default branch only |
| **Entry** | One pull request in the line, at one commit |
| **Batch** | 1 to 4 entries that are tested and landed together. A project has at most one at a time |
| **Client** | A program on any machine that joins pull requests and does the work on GitHub: lune, or `garimpo-cli` |

garimpo decides, and clients act. garimpo keeps the line in Postgres and picks what happens next. A
client has the git clone and the GitHub login.

## The Line

### Which Projects Can Have One

The project turns `merge_queue` on, isn't a
[shadow project](../gitops-runbook.md#field-reference), and the rules of its default branch:

- require a pull request, with no approvals
- require `garimpo / all`, and accept it only from garimpo's App
- require branches to be up to date before merging
- block force pushes

garimpo reads the rules from GitHub and says which one is missing. The eight repositories checked
for this design have all of them.

`merge_queue` has three values, because a line is useful before anything lands through it:

| Value | What happens |
| --- | --- |
| `"off"`, the default | There is no line |
| `"observe"` | Pull requests join, wait and leave. garimpo forms no batch, and they land as today |
| `"land"` | garimpo forms batches, and clients land them |

### Joining

A client asks garimpo to add a pull request at a commit. garimpo reads the pull request from GitHub
and accepts it if:

- it is open, isn't a draft, targets the default branch, and isn't from a fork
- its head is the commit that the client named
- it isn't in the line already, and the line has fewer than 100 entries

An entry is **ready** once its own `garimpo / all` has passed at that commit, on any version of
`main`. It can join earlier. It keeps its place, and batches pass it over until it is ready.

The pull request's own run stays for two reasons:

- It finds most failures before they can spoil a batch.
- It is the trust check. garimpo starts it only for trusted senders, and a
  [held run](../gitops-runbook.md#hold-bot-pull-requests) only when a person asks for it. Without
  it, a trusted client would push the code of an untrusted author, and that code would run.

**A waiting pull request is never rebased.** The batch brings it up to date, so the runs after each
rebase go away.

### Order

First come, first served. A client can put its entry first or before another one. That changes who
is in the next batch, never the open one.

### Leaving

| Reason | When | To return |
| --- | --- | --- |
| `landed` | It is on the default branch, through a batch or without one | |
| `failed` | The [search](#when-the-combined-run-fails) found it | A new commit, or a person puts it back |
| `conflict` | It doesn't merge with the default branch | A new commit |
| `changed` | Somebody pushed to it | Join again |
| `closed` | It was closed, or became a draft | Join again |
| `withdrawn` | A client or a person took it out | Join again |

garimpo shows the place, and later the reason, in a check called `garimpo / queue` on the pull
request. It already may write checks. Don't make this check required.

### Several Clients

Clients connect to a new gRPC service, `QueueService`, with a token of a new scope, `queue`, made
for named projects. A client asks for work and gets one item with a lease of 60 seconds, which it
renews, as workers do for jobs. If a client goes away, the lease ends and the next one that asks
gets the item. After three failed tries of one item, the line [pauses](#when-the-line-pauses). A
merge that GitHub refuses because `main` moved isn't a failed try.

Each item does no harm when it is done twice:

| Work | What the client does | If it is done twice |
| --- | --- | --- |
| Build | Combines the entries, pushes the branch `garimpo-queue/<batch>`, opens the batch's pull request | The push names the commit it replaces, so the second one is refused. garimpo finds the pull request by its branch |
| Move | Moves that branch to another commit of the batch | It is there already |
| Land | Merges the batch's pull request, and names the tested commit | GitHub merges a pull request once |
| Clean up | Closes the other pull requests with a link, and deletes the branch | They are closed already |
| Give up | Closes the batch's pull request without a merge, and deletes the branch | It is closed already |

Any client can do any item, also for pull requests of another machine, because everything it needs
is on GitHub. It doesn't touch the checkouts or the branches of the entries.

garimpo doesn't take a client's word that something landed. It reads it from GitHub's webhooks, and
from the API if one is late.

**A batch of two to four ends only when GitHub shows its pull request merged or closed.** garimpo
gives a batch up when `main` moved, when an entry left, or when nothing in it can land. A client may
be merging it at that moment, so garimpo has it closed first. If the merge was faster, the batch
landed, and its entries don't go into another one. A batch of one has no pull request of its own to
close.

**If no client is connected, the line stands still.** Entries keep their places, and the page says
that the line waits for a client. People can still merge by hand.

### When the Line Pauses

A paused line keeps its entries, and others can join and leave. Nothing is built, tested or landed.
The page shows the cause.

| Cause | It goes on when |
| --- | --- |
| One work item failed three times. The page shows GitHub's error | A person resumes it |
| The worker found another tree than the client's | A person resumes it |
| `main` got another tree than the tested one | A person resumes it |
| `main` moved under three batches in a row | A person resumes it |
| The ruleset lacks a rule that the line needs | garimpo sees the rule again |
| [`main` is red](#when-main-is-red), and the first entry of a batch failed | `main` is green, or a person resumes it |

The fourth cause is a limit. Without it, merges outside the line could cost run after run while
nothing in the line lands. The count starts again when a batch ends for another reason, and when the
line goes on after a pause.

A paused line has one cause. The first one stays, with one exception: a cause that only a person can
end replaces one that can end without them. Otherwise a green `main` could resume a line that needs
a person.

## A Batch

garimpo forms a batch as soon as there is a ready entry and no open batch. It doesn't wait for more,
because others gather while a run goes on.

1. **Already up to date?** If the first ready entry contains the tip of `main`, it lands at once,
   with no run. Its own run was on top of this `main`.
2. **Only one ready?** It needs no combining. The client updates its branch with `main` through
   GitHub. That doesn't count as a push to it, if the parents of the new commit are the branch's
   last commit and the tip of `main`. The worker checks its tree as below. Its next run is the
   batch's run, and it shows as Merged in the end.
3. **Two to four?** The client starts from the tip of `main` and adds one squash commit per entry,
   in order. `git merge-tree` does this without a checkout, from Git 2.38 on.

```text
 main ──▶ c1 ──▶ c2 ──▶ c3 ──▶ c4 = garimpo-queue/<batch>
          #12    #15    #16    #18
```

An entry that conflicts with `main` leaves the line. One that conflicts only with an earlier entry
stays in its place for the next batch. Neither costs a run.

The batch's pull request is an ordinary one, and so is its run. It gets no secrets and publishes
nothing. Its base is `main`, so `when.paths` sees the changes of all entries. Three things differ:

- It has `high` priority, because the whole line waits for it. It keeps the
  [Nix root limit](002-slots-and-runs.md#nix-roots) of a raised pull request.
- The worker that evaluates it does the same merges and compares the trees. A client that left out
  or changed something fails the run. Nobody leaves, and the line pauses and names the client. Both
  set the merge options themselves, because the git configuration of a machine can change the tree.
- Pushes to `garimpo-queue/` start no run by themselves, also if `triggers.branches` matches them.
  Otherwise the run could count as a push, with other steps.

garimpo writes the title and text of the batch's pull request and of its commit: the numbers and
titles, and the `Closes #…` of each entry, so that issues close and [loops](009-loops.md#lifecycle)
see the merge. It takes out `[skip ci]` and similar markers, because one of them would skip the
deploy of the whole batch.

## When the Combined Run Fails

**One pull request leaves the line. Finding it takes at most 2 more runs.**

First, garimpo runs the failed jobs again, once, on the same commit. A flaky test then costs a few
jobs, and nobody loses their place. If they pass, the batch lands.

If they fail again, garimpo searches for the first entry that turns the batch red. `c1` to `c4` are
already on GitHub, so it tests the first two entries and then one more commit. ✓ passed, ✗ failed:

| First bad one | Runs after `c4` ✗ | Lands now | Leaves | Back to the front |
| --- | --- | --- | --- | --- |
| `#12` | `c2` ✗, `c1` ✗ | nothing | `#12` | `#15`, `#16`, `#18` |
| `#15` | `c2` ✗, `c1` ✓ | `#12` | `#15` | `#16`, `#18` |
| `#16` | `c2` ✓, `c3` ✗ | `#12`, `#15` | `#16` | `#18` |
| `#18` | `c2` ✓, `c3` ✓ | `#12`, `#15`, `#16` | `#18` | nothing |

- **What lands has passed its own run** on this `main`, so landing it costs nothing more.
- **The one that leaves** turned a green commit red. It can be innocent alone and only clash with
  one before it. That one has landed by then, so its author sees the failure after a rebase.
- **A run that was cancelled or lost its worker** isn't a failure. garimpo's
  [automatic retries](../worker.md#automatic-retries) handle it.
- **Only the first run of a batch gets the rerun.** A flaky test in a search run can thus blame the
  wrong one. A person can put it back.

### What It Costs at Most

| Entries in the batch | 1 | 2 | 3 | 4 |
| --- | --- | --- | --- | --- |
| Extra runs, at most | 0 | 1 | 2 | 2 |

Add the one rerun of the failed jobs. For a whole line where `b` pull requests leave and `g` land,
it is at most `3b + ⌈g / 4⌉` runs, as long as `main` is green and nobody pushes to it or to an entry
meanwhile.

Batching pays off while most green pull requests also pass together. This is the mean for full
batches. One at a time, it is 1 run for each.

| Chance that a green pull request fails in a batch | 0% | 5% | 10% | 20% | 30% |
| --- | --- | --- | --- | --- | --- |
| Runs per pull request, after its own run | 0.25 | 0.37 | 0.49 | 0.74 | 0.99 |

### When `main` Is Red

The search trusts that `main` itself passes. If the newest finished run of `main` failed in a job
that pull requests also run, batches have one entry. If it passes, it lands, which is how a fix gets
in. If it fails, it stays, and the line pauses until `main` is green or a person resumes it. A
failed deploy doesn't count, because pull requests don't run it.

`main` can also turn red while a larger batch is open. The search goes on, but it can't blame the
first entry, because only `main` is below it. That entry stays too, and the line pauses. A later
entry can still leave, because the commit before it passed.

## Three Ways to Land

garimpo's GitHub App has these permissions today: **Checks: write**, and **Contents**, **Pull
requests** and **Metadata: read**.

| | 1. A client merges | 2. garimpo merges | 3. garimpo moves `main` |
| --- | --- | --- | --- |
| How | It calls GitHub's merge API on the batch's pull request, with the tested commit | The App makes the same call | The App sets `main` to the tested commit, as a fast-forward |
| **New permissions of the App** | **None** | Contents: write. Pull requests: write. Workflows: write, if an entry changes `.github/workflows` | The same as 2, and a bypass of the pull request rule. A bypass covers a whole ruleset, so each repository must move that rule to a ruleset of its own |
| Permissions of the client | Those of the person's login: write to contents and pull requests, and the `workflow` scope for workflow files | None | None |
| Works while all clients are off | No | Yes | Yes |
| `main` gets | A new commit with the tested tree | The same as 1 | The tested commit itself, one per pull request |
| The entries show as | Closed, with a link | Closed, with a link | Merged, if garimpo first moves each branch to its commit |
| If `main` has moved | GitHub refuses: the branch isn't up to date | The same as 1 | GitHub refuses: it isn't a fast-forward |
| If somebody steals the App's key | They can fake a check, but can't push | They can push a commit **and** mark it as passed | The same as 2 |

**Way 1 is recommended.**

- It needs no permission that garimpo doesn't have, and lune already lands this way.
- It keeps two keys apart. garimpo says that a commit passed, and somebody else merges it. In ways 2
  and 3, one server holds both, and the required check no longer protects `main` from it.
- Its weak point is small here: the machines that open pull requests are on when there is one to
  land.

If the line must move while they are off, run one more client on the homelab, with a GitHub App of
its own. The keys stay apart, and the design doesn't change. garimpo must then trust that App's
login, and not [hold](../gitops-runbook.md#hold-bot-pull-requests) its batches as a bot's.

Ways 2 and 3 remain possible: only the work items move into the server.

Ways 1 and 2 don't work where a ruleset asks for approvals, because the batch's pull request is new
and nobody has approved it.

## What Keeps the Guarantee

**Nothing reaches `main` that wasn't tested on top of the `main` it lands on.** GitHub enforces it,
as today, so a bug in garimpo's line or in a client can't break it alone.

| What could go wrong | What stops it |
| --- | --- |
| `main` moved after the run | The ruleset requires an up-to-date branch, so GitHub refuses the merge. The entries go into a new batch on the new `main` |
| The batch's branch moved after the run | The merge names the tested commit, and GitHub refuses any other |
| Someone else reports `garimpo / all` | The ruleset accepts it only from garimpo's App |
| The check passes although nothing passed | A shadow project reports `neutral`, and GitHub counts that as passed. Shadow projects can't have a line |
| An untested part of a batch lands | Each part lands only with a passed run of its own commit. Postgres refuses anything else |
| A pull request gets a push while its batch is open | It leaves, and the others go into a new batch |
| It gets a push during the merge itself | It stays open, because garimpo closes an entry only at the commit that landed |
| The commit on `main` differs from the tested one | A squash makes a new commit, but its tree is the same. garimpo compares them after each landing. If they differ, the line stops and garimpo alerts |
| Somebody loosens the ruleset | garimpo reads the rules before each landing, and pauses the line if one is missing |

garimpo reads the rules with **Metadata: read**. GitHub shows the list of who may bypass them only
to those who can edit the ruleset, so garimpo can't check that.

People can still merge outside the line. That is safe, and costs the open batch one new run.

## What Postgres Enforces

Five tables hold the line. Step 7 adds the work items with their leases.

| Table | One row is |
| --- | --- |
| `merge_queue_lines` | The line of a project |
| `merge_queue_entries` | An entry, also after it has left |
| `merge_queue_batches` | A batch, also after it has ended |
| `merge_queue_batch_entries` | An entry in a batch. An entry can be in one batch after another |
| `merge_queue_batch_runs` | A run of a batch. The rerun of the failed jobs is a row of its own |

Postgres refuses whatever breaks one of these rules:

- A line runs, or is paused for one of the [causes above](#when-the-line-pauses).
- A project has at most one open batch, and a paused line forms none.
- A pull request has at most one entry that hasn't left.
- An entry, its batch and the runs of that batch belong to the same project.
- A batch has 1 to 4 entries, each at a fixed commit and a fixed place.
- A batch keeps the commit of `main` that it was built on. All its runs are on top of it.
- A batch can land only at a commit whose run succeeded.
- A batch ends once, as landed or given up, and never opens again.
- An entry that has left has one reason and never comes back. Joining again makes a new one.

Some of them need a closer look:

- **The commits `c1` to `c4`** are `combined_sha` in `merge_queue_batch_entries`. Each is set once,
  before the first run. An entry that conflicted never gets one, so no run tests it and it can't
  land with the batch.
- **A run of a batch** is a pull request run of one of these commits. Its `base_sha` is the batch's
  commit of `main`. GitHub sets it to the tip of `main` at the push, which doesn't prove that the
  commit is on top of it. The ruleset and the worker's comparison of the trees do.
- **The result of a run** is stored when it finishes, and never changes. A person can run a
  succeeded run again later, and the batch can still land.
- **The rerun of the failed jobs** gets its row once the run runs again. Before that, Postgres refuses
  the row, so one failure can't count twice.
- **Whether an entry is ready** isn't stored. It follows from the runs of its commit.

## The Rules in Code

The `merge_queue` crate holds the rules of the line as pure functions, without I/O or a clock:

| Function | What it answers |
| --- | --- |
| `form_batch` | Which entries are the next batch, or which one lands without a run. A paused line gets none |
| `Batch::combine` | After the client's merges: what is left of the batch, who leaves for a conflict with `main`, and who stays for the next batch |
| `Batch::next_step` | Which commit to test next, whether to run the failed jobs again, or how the batch ends |
| `LineState::after` | Whether the line runs or is paused after an event, and why |

`next_step` takes all finished runs of the batch in order, so garimpo can ask again after a restart.
`Batch::new` makes the batch again from its entries, and `MainMoves::new` the count of a running
line. A run that was cancelled or lost its worker isn't a finished one. A merge that GitHub refuses
because `main` moved is the event `BatchGivenUp(MainMoved)`, not a failed try.

`MainPassed` and `RulesComplete` change only a line that is paused for that cause. garimpo sends
them each time it sees a green `main` or all the rules, not only when that changes. Otherwise a
`main` that turned green just before the line paused would leave it paused.

## What It Should Save

The 279 landings took at least 466 runs: one each, and a second one for 187. With a line, each pull
request still has its own run. If every batch were full and green, they would take 349: 279 and
another 70. `main` also gets one push per batch, so it has fewer runs and deploys.

**How often four are ready at once isn't known.** lune can already batch, but only 6 of the 250
landings from 21 to 25 December were batches. It sees only its own machine, which may be part of the
reason. Steps 4 to 6 measure it before anything lands through the line.

[Reusing on `main` what a pull request passed](https://github.com/lorenzolfm/garimpo/issues/704)
works for batches too, because `main` gets the tree that was tested.

## Left Out

- **Two batches at once.** The second would guess that the first passes. A wrong guess wastes a run,
  and the workers are
  [already full at busy hours](https://github.com/lorenzolfm/garimpo/issues/742).
- **More than 4.** Eight would need up to 3 more runs to find the bad one, and save 0.125 of a run
  for each pull request.
- **Lines for other branches.**
- **Joining from the web app, a comment or a label.** It can be added without changing the line.

## Implementation Steps

Each step is one pull request that can merge and deploy alone. The line is off in every project
until `projects.toml` sets [`merge_queue`](#which-projects-can-have-one). Step 6 also needs a pull
request in homelab for that.

| # | Where | What | Needs |
| --- | --- | --- | --- |
| 1 | None | Try the merge in a scratch repository, as listed below, and correct this document | |
| 2 | garimpo | **Built:** [the rules](#the-rules-in-code) as pure functions without I/O, like the `scheduler` crate: form a batch, search, pause. Property tests for the limit on extra runs, and that nothing lands without a passed run | |
| 3 | garimpo | **Built:** [the tables](#what-postgres-enforces), their constraints and queries. Only tests use the queries, so they are behind the `testing` feature until step 4 | 2 |
| 4 | garimpo | The project setting with `"off"` and `"observe"`, the check of the ruleset, the `queue` scope, and `QueueService` to join, leave, list and watch. The `garimpo / queue` check. Metrics: length of the line, how many are ready at once, why entries leave. **Batches don't exist yet** | 3 |
| 5 | garimpo-cli | `queue join`, `leave` and `list` | 4 |
| 6 | lune | With `"observe"` set for the first project, a flow that is ready to land also joins the line, but still lands as today. **After a week, look at how many were ready at once, and decide whether to go on** | 4, decision 3 |
| 7 | garimpo | Work items with leases, the build, the run of a batch, giving one up, and the comparison of trees by the worker. Upgrade the workers before turning it on | 6 |
| 8 | garimpo | The rerun, the search, and what happens when `main` is red | 7 |
| 9 | garimpo | Landing, the comparison after it, the clean-up, and the value `"land"` of the setting. `garimpo.github.pull_requests` counts an entry that landed as merged | 8, decisions 1 and 2 |
| 10 | garimpo-cli | `queue work`: a client that builds and lands, for any machine with `git` and `gh`. `queue resume` for a paused line | 9 |
| 11 | garimpo | The page of the line, the runbook, and the security policy | 9 |
| 12 | lune | Lands through the line where the project has one, stops rebasing while it waits, and treats a pull request that is closed as `landed` as merged | 10 |
| 13 | homelab | Set `"land"` for the first project. After a week, compare the runs per landing with the week before, then set it for the others | 12 |

An older lune can keep landing by itself during steps 12 and 13. To garimpo, that is a merge outside
the line.

Step 1 answers what GitHub's documentation doesn't:

- What the merge API answers when `main` moves just before the call.
- Whether a merge that changes `.github/workflows` needs more than Contents: write.
- Whether GitHub's update of a branch gives the same tree as `git merge-tree` in the worker.
- Whether a ruleset that requires a pull request lets a person push the head of an open one to
  `main`. If so, a client could land the tested commit itself, and garimpo would still need no
  permission.
