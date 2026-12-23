# Loops

A **loop** is a standing question about one project, such as "keep the test suite trustworthy". An
agent looks into it on a schedule and answers with **suggestions**. A person reads the evidence,
picks an option and starts it. Nothing is filed, pushed or merged until then.

This document specifies the model, the runs, the screens and the first slice
([#594](https://github.com/lorenzolfm/garimpo/issues/594)). The runner itself is described in
[the analyst guide](../analyst.md).

## The Flow

```text
 Suggest ──▶ Options ──▶ Start ──▶ Ready for review ──▶ Reflect
 a loop      2 or 3,     a person   the pull request     a person says
 run finds   one is      files the  that closes the      whether it
 a problem   recommended issue      issue is ready       worked
     ▲                                                       │
     └───────── dismissals and outcomes go in the prompt ────┘
```

The shape comes from Stitch Loop. What garimpo keeps, changes and leaves out:

| From Stitch Loop | Here | Why |
| --- | --- | --- |
| Suggestions with options, one recommended | Kept | Comparing options is the decision |
| Start is the only way to act | Kept | A person answers for every change |
| Reflect on what merged | Kept, answered by a person | A loop needs to know what worked |
| The agent writes the code | Left out | garimpo files the brief. A person or lune builds it |
| Free-form analysis | Every suggestion cites evidence that garimpo checks | An unchecked claim costs a person's time |

## What Already Exists

| Part | What it does | What happens to it |
| --- | --- | --- |
| Sentinel ([007](007-sentinel.md)) | Fixed rules over telemetry, with its own ledger and policy for GitHub issues | Unchanged. The inbox links to it |
| CI insights ([#156](https://github.com/lorenzolfm/garimpo/issues/156)) | Fixed rules over CI timings, measured again after the issue closes | Unchanged. The inbox links to them, and a loop may read them |
| Analyst ([#250](https://github.com/lorenzolfm/garimpo/issues/250)) | An agent under a lease, with a read-only token, whose answers are verified | Reused. A loop run is a third kind of analysis |

Sentinel and CI insights keep their own tables. They come from rules, repeat, and are deduplicated by
fingerprint. A suggestion comes from an agent, is made once, and has options. Putting the three in one
list is a later slice, on the way to the single ranked inbox of
[#589](https://github.com/lorenzolfm/garimpo/issues/589).

## Model

```text
 project ─┬─ context items   links, notes, instructions
          └─ loops           objective, cadence, reads, budget
               ├─ runs       analyses of kind `suggest`: tokens, cost, what was rejected
               └─ suggestions
                    ├─ options    2 or 3: impact, scope, risk, brief
                    ├─ evidence   signals, runs and pages
                    └─ events     each state it entered, and when
```

- **Context item.** Something every loop of the project should know. A *link* has a title and an
  HTTPS URL, a *note* states facts, and an *instruction* says how to work. The agent has no web
  access, so it sees a link's title, URL and description but not the page.
- **Loop.** An objective in plain words, a cadence (by hand, daily or weekly), the data it may read,
  and a weekly budget of runs and tokens. A loop can be paused, and is never deleted, because its
  suggestions refer to it.
- **Suggestion.** A problem, its evidence, and two or three options. One is recommended.

### Lifecycle

| State | Entered when | By |
| --- | --- | --- |
| `new` | A run's suggestion passes the checks | garimpo |
| `started` | A person starts an option, and the issue is filed | A person |
| `in_progress` | A pull request that closes the issue is open as a draft | GitHub |
| `ready_for_review` | That pull request is ready for review | GitHub |
| `merged` | That pull request merged | GitHub |
| `closed` | The issue closed and no such pull request merged | GitHub |
| `reflected` | A person records whether it worked | A person |
| `dismissed` | A person dismisses it with a reason | A person |

The `track-suggestions` cron reads GitHub every 5 minutes. It follows the pull requests that GitHub
itself says will close the issue, so a pull request needs `Closes #123`. One that only mentions the
issue changes nothing. A pull request that goes back to draft, or closes without merging, moves the
suggestion back. `merged` and `closed` wait for Reflect and aren't read again.

Postgres enforces the lifecycle: which columns each state has, and which moves exist.

## Runs

### Which Agent

A run uses **Claude, through the existing `garimpo-analyst` runner**.

| Choice | Verdict |
| --- | --- |
| `garimpo-analyst` | **Chosen.** It has leases, retries, a token for one project that dies with the attempt, no shell, files or web, and it verifies evidence |
| The Claude API from the server | The server would need an API key, and the bill would be separate from the subscription that is already paid for |
| An agent run by lune | It works in a checkout with a shell. A loop run must only read |

The prompt and the schema come from the server, so a runner that is already deployed can run loops.
It needs an update only to report cost.

### What a Run Reads

A run gets an analyst token for its project. For a loop, garimpo also hides and refuses the tools
outside what the loop may read, on the server, so the prompt is not what enforces it.

| Read | Tools |
| --- | --- |
| `runs` | `list_runs`, `get_run` |
| `job_logs` | `job_log` |
| `tests` | `list_crashes`, `list_schedules`, `list_fuzz_targets_and_runs`, `list_mutation_runs` |
| `signals` | `list_signals`, `query_metrics`, `query_logs`, `query_traces`, `get_project_observability` |
| `insights` | `list_insights` |

No read covers a project's [integrations](../integrations.md), so a loop can't use their tools.

A loop reads at least one of `runs`, `tests` and `signals`, because only those give evidence that
garimpo can check. A loop with pages needs none of them: its evidence is the pages, which the runner
opens itself. See [the design canvas](010-design-canvas.md) and
[the pages of a template](011-loop-templates.md#pages).

**What a loop reads goes to Anthropic.** Creating a loop is the consent, and the form says so. It is
separate from the opt-in on the Observability page, which covers analyses that garimpo queues by
itself. Turning that one off leaves loops alone. Pausing a loop cancels its open run and revokes its
token.

### Budgets

Before each run, by hand or by cadence, garimpo checks:

- the loop's runs in the last 7 days
- the loop's tokens in the last 7 days, input and output, including cache reads
- the analyst's daily budgets, which loops share: 20 for all projects and 5 for one. A revision of a
  design counts in the first and in the loop's budgets, and not in the 5

A run that has started isn't stopped by the token budget, so a loop can pass it once. The bound on one
run is 40 turns and 20 minutes.

Each run records its tokens and the cost that Claude reports. On a subscription nobody is billed that
amount. It shows what the run would cost at API prices, and makes loops comparable.

### What Is Checked

A suggestion is rejected, with the reason shown on its run, when:

- it doesn't have two or three options, or recommends one that isn't there
- it cites nothing
- it cites a signal that this run didn't read, or whose value is more than 5% off when garimpo runs
  the query again
- it cites a CI run that isn't in the project
- it cites a page that this run didn't visit, something that the page doesn't have, or a measure that
  is more than 5% off
- it lacks the evidence that the loop's [template](011-loop-templates.md#the-templates) asks for
- an earlier suggestion of the project has the same title, whatever its state
- the loop already has 20 new suggestions

garimpo checks that a cited run exists, and shows its state and branch beside the agent's note. It
can't check the note, and the page says that.

### Learning

The prompt lists the loop's earlier suggestions: title, state, why each was dismissed, and whether the
ones that shipped worked. The agent is told not to repeat them and to learn from the reasons. This is
the first step of [#590](https://github.com/lorenzolfm/garimpo/issues/590).

Log lines, commit messages and branch names can be written by anyone, and so can influence what the
agent suggests. That is why a run can't write, evidence is checked, and a person reads the exact issue
text before it is filed.

## Start

1. The suggestion page shows the full issue text of the selected option: the problem, the evidence,
   the brief and the options not taken. The title and the text can be edited.
2. **Start** files exactly that text in the project's repository, plus a footer with a link back and a
   hidden marker.
3. The page then shows the issue, and `lune start --ship <issue>` to copy. garimpo can't reach lune
   from the server, so a person runs it.

garimpo reserves the suggestion for 5 minutes, files the issue, then records it. Two clicks can't file
two issues. If garimpo stops between filing and recording, the reservation runs out and the page warns
that an issue may already exist, and says what to look for. The same warning stays when GitHub times
out or fails without saying whether it filed the issue. When GitHub refuses, nothing was filed and the
suggestion is new again.

`@name` in text that the agent wrote is broken up so that it notifies nobody. Text that a person types
is left alone.

Start needs an admin session and is written to the audit log, like handing off a CI insight.

## Screens

| Route | Shows |
| --- | --- |
| `/inbox` | Suggestions of every project: **Needs you**, **In flight** and **Done** |
| `/projects/<slug>/loops` | The project's context, its loops with their last run, and the templates for a new one |
| `/projects/<slug>/loops/<loop>` | The loop's board by lifecycle, its runs with tokens and cost, and its settings |
| `/suggestions/<id>` | Evidence, options side by side, the editable issue, and the history. A design suggestion also has [a canvas](010-design-canvas.md) |

- **Needs you** is what waits for a person: ready for review first, then new, then merged or closed
  without a reflection. New ones are ordered by the impact that the agent claims, then by age.
- The inbox works from the keyboard: `j` and `k` move, `Enter` opens, `?` lists the shortcuts. Each
  row is also a plain link. On a suggestion, `1` to `3` choose an option.
- The board's columns stack on a phone. States have a label and not only a color.
- Each page has its empty, loading and error states. An empty one says what to do next.

## Slices

The first slice shipped the whole path with one template, "Trustworthy tests": model, runs, inbox, Start,
tracking and a Reflect that a person fills in.

Later slices, each an issue of its own:

- Sentinel findings and CI insights in the one inbox
  ([#599](https://github.com/lorenzolfm/garimpo/issues/599))
- Reflect by measuring the cited signals again
  ([#600](https://github.com/lorenzolfm/garimpo/issues/600))
- Hand a started suggestion to lune from garimpo
  ([#601](https://github.com/lorenzolfm/garimpo/issues/601))
- Files and skills in a project's context
  ([#602](https://github.com/lorenzolfm/garimpo/issues/602))

Already planned: learning beyond the prompt
([#590](https://github.com/lorenzolfm/garimpo/issues/590)) and more data to read
([#595](https://github.com/lorenzolfm/garimpo/issues/595)). [The design canvas](010-design-canvas.md)
([#596](https://github.com/lorenzolfm/garimpo/issues/596)) and [the templates](011-loop-templates.md)
([#597](https://github.com/lorenzolfm/garimpo/issues/597)) build on this model.
