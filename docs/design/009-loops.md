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
| Reflect on what merged | Kept. garimpo measures it, and a person can overrule it | A loop needs to know what worked |
| The agent writes the code | Left out | garimpo files the brief. A person or lune builds it |
| Free-form analysis | Every suggestion cites evidence that garimpo checks | An unchecked claim costs a person's time |

## What Already Exists

| Part | What it does | What happens to it |
| --- | --- | --- |
| Sentinel ([007](007-sentinel.md)) | Fixed rules over telemetry, with its own ledger and policy for GitHub issues | Its rules and tables stay. It appears on `/loops` as the virtual built-in **Reliability** loop for every enabled project, and its findings also appear in `/inbox` |
| CI insights ([#156](https://github.com/lorenzolfm/garimpo/issues/156)) | Fixed rules over CI timings, measured again after the issue closes | Its rules and tables stay. It appears on `/loops` as the virtual built-in **CI speed and tests** loop for every enabled project, and its insights also appear in `/inbox` |
| Analyst ([#250](https://github.com/lorenzolfm/garimpo/issues/250)) | An agent under a lease, with a read-only token, whose answers are verified | Reused. A loop run is a third kind of analysis |

Sentinel and CI insights keep their own tables with zero schema migration. They come from rules,
repeat, and are deduplicated by fingerprint, whereas a suggestion comes from an agent, is made once,
and has options. Projecting Sentinel and CI insights as virtual built-in loops on `/loops` gives
every enabled project a single home for standing checks and custom loops, while [the inbox](#the-inbox)
keeps the three in one cross-project queue.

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
suggestion back. `merged` and `closed` wait for Reflect and aren't read again. A suggestion that cites a
signal is [checked by garimpo](#did-the-fix-work) instead. One that cites only CI runs keeps the
outcome that a person fills in.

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
ones that shipped worked. For each fix that garimpo [checked](#did-the-fix-work), it also gives the
verdict with the values before and after. The agent is told not to repeat what failed and to learn from
the reasons. This is the first step of [#590](https://github.com/lorenzolfm/garimpo/issues/590).

Log lines, commit messages and branch names can be written by anyone, and so can influence what the
agent suggests. That is why a run can't write, evidence is checked, and a person reads the exact issue
text before it is filed.

## Start

1. [The item's page](#one-page-for-each-item) shows the full issue text of each option: the problem,
   the evidence, the brief and the options not taken. The title and the text can be edited.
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

## The Inbox

`/inbox` is the only list of what garimpo found: Sentinel findings, CI insights and the suggestions of
loops. Each kind keeps its own table, its own actions and its own policy for filing issues. The inbox
only reads them, grades them and groups them. A row opens [the item's page](#one-page-for-each-item),
and nothing is filed from the list.

What isn't a list of problems is on [the checks page](#check-now): the last sweeps, what Sentinel
decided and why, its budgets, and Learning.

An agent reads the same rows and items over MCP with [`list_inbox` and
`get_inbox_item`](../mcp.md#list_inbox). It can't start, archive, snooze or grade anything.

### Trays

| Tray | Sentinel findings | CI insights | Suggestions |
| --- | --- | --- | --- |
| **Needs you** | A suggestion waits, or the finding is held | Open, with no issue | New, ready for review, or merged or closed with no reflection |
| | [A fix](#did-the-fix-work) didn't work, made it worse, can't be judged, or waits for **Check now** | The same | The same |
| **In flight** | The issue is open, or is being filed, or the fix is **Verifying** | The issue is open, or the fix is being measured or **Verifying** | Started, in progress or **Verifying** |
| **Snoozed** | Snoozed | | |
| **Done** | Fixed, muted, closed, or stopped by itself | Fixed, resolved, measured or dismissed | Fixed, reflected or dismissed |

An insight that stopped being true before anyone started it says **Stopped by itself**, with the
reason. Only a person's answer says **Dismissed**.

A muted finding is in **Done**, and the state filter finds it. **Unmute** on its page puts it back: it
is held until the next sweep decides what to do with it. A finding that `sentinel.toml` or an accepted
change mutes has no such button, because the rule would mute it again. The page says which one it is.

### Stopped on Its Own

A finding that [stopped](007-sentinel.md#a-finding-that-stops) before anyone acted leaves **Needs you**
and the number in the navigation, and goes to **Done** as **Stopped by itself**. For a day it is also in
**Stopped on its own**, a closed group at the end of **Needs you**, with when it started and when it
stopped. So an incident at night isn't lost, and doesn't hide what still needs you. The search and the
filters apply to the group too.

**A finding that keeps coming back stays in the list.** It came back when Sentinel saw it again after it
had stopped. Its row and its page say how often that was in the last 7 days. With 2 times or more it
stays in **Needs you** when it stops, held with the reason "it stopped for now, but it keeps coming
back". Its suggestion is withdrawn like any other, and a person can still press **Start**. It leaves
the list once fewer than 2 of those times are in the last 7 days.

A finding that came back a day or more after its issue was closed as completed follows the same rules.
Until it stops, it stays in the list. The weekly digest never comes back, and a finding that a rule
mutes stays in **Done**, however often it comes back.

### One Problem, One Item

A **problem** is one finding, one insight or one suggestion. The number on each tray, the numbers of a
group, "4 together" and the number in the navigation all count problems, and each problem once.

Until [#650](https://github.com/lorenzolfm/garimpo/issues/650), garimpo also made an insight from each
metric, log and trace finding. It was a copy of the finding, one for each project that matched. garimpo
doesn't make them any more, and the finding stays:

| The copy | What happens to it |
| --- | --- |
| Open, and nobody started it | It is closed, and leaves the inbox. That isn't a dismissal, so nothing learns from it. Its address opens the finding |
| Started | It stays in **In flight** with its issue and its history, until its fix is measured |
| Finished or dismissed by a person | It stays in **Done** with its history |

A copy and its finding are still one problem:

- In the same tray they're one row, with one grade: the finding's.
- A finding that would wait in **Needs you** follows its started copy to the copy's tray.
- Nobody can start the same problem twice. While an item of a problem has work under way, **Start** on
  the others is blocked, says why, and links to that item. The server checks it again when it files,
  so the CLI and the API follow the same rule. Reopening an issue after a failed fix is a start too. A
  comment on an issue, or the note that a finding stopped, isn't.
- A started copy whose fix failed still blocks its finding, but not another copy in the same state, so
  one of them can always be started again.

### Grades

Every item has one of four grades. Fixed rules decide it, and the item says in one sentence why. A
model's opinion alone never decides a grade.

| Grade | Meaning |
| --- | --- |
| **Critical** | Act now. Users are affected or data is at risk now |
| **High** | A regression, or it becomes critical if left alone |
| **Medium** | Worth fixing this week |
| **Low** | An improvement |

The rules for findings are in [Sentinel's design](007-sentinel.md#grades). The others are:

| Item | Grade |
| --- | --- |
| [Old copy of a finding](#one-problem-one-item) | The grade of the finding, or Medium when the finding is gone |
| Insight about something that was fixed and came back | High |
| Insight about a fuzz crash | High |
| Insight about flaky checks, crash rate, fuzzing speed, queue wait or a trace anomaly | Medium |
| Insight that a person wrote | Medium |
| Any other insight, such as a slow check or surviving mutants | Low |
| Suggestion that claims a high impact and cites a measurement or a run that garimpo checked | Medium |
| Any other suggestion | Low |

No insight or suggestion is Critical by rule, because neither says what is happening now.

**A person can change the grade** in the row's details, or go back to the rules. Each change is kept
in `inbox_regrades`, with what the rules said at that time, and is written to the audit log. The
Learning page counts the changes of Sentinel findings beside the other
[outcomes](007-sentinel.md#outcomes). A person's grade stays until the rules grade the item higher
than they did when the person decided. Then the higher of the two applies, so a site that goes down
isn't hidden by an old "Low".

### Act Now

Critical items in **Needs you** and **In flight** are pinned above everything in their own lane, the
one that has been open for longest first. The lane ignores the search and the filters, so a filter
that someone forgot can't hide an outage. The navigation shows how many problems it has on every page,
and refreshes the number each minute. It stops after 5 minutes without input, so an open page that nobody
uses doesn't keep its session alive, and starts again at the next input. With none, the lane is one
quiet line. When Sentinel is paused, or its findings can't be loaded, the page says so instead of
claiming that all is well.

### Groups

Below the lane, each item is in one group, and each group is a card:

| Group | Holds |
| --- | --- |
| **Reliability** | Findings of metrics, logs and alerts |
| **CI and delivery** | Findings of probes and alerts about CI, runners, workers, builds or deploys, and insights about CI time |
| **Tests** | Crashes, mutants, repeated failures and flaky tests, from findings and insights |
| **Performance** | Findings and insights about traces, latency or speed |
| One for each loop | The suggestions of that loop |

A card shows its name, how many problems are new in each of the last 14 days, and the last 7 days
against the 7 before. Then it counts the problems that are suggested, in progress and ready for
review, and shows its first three rows. **Show all** opens the whole group, 50 rows at a time. Cards
collapse.

A person can group by project instead. A cookie remembers the choice. A finding belongs to the project
that its evidence, its issue or its suggestion names, or that has the name of its subject. Findings of
no project, and rows that span several, have their own cards.

### Order

Rows are sorted by:

1. grade
2. state: ready for review, waiting suggestion, held, then waiting for a reflection
3. kind: findings, insights, then suggestions
4. what the kind itself ranks by: the score of an insight, or the impact that a suggestion claims
5. age, the oldest first

**Done** is sorted by when it ended, the latest first.

### One Cause, One Row

Findings that share a probable cause, or that repeat, are one row, such as "3 services restarting:
api, web and db", that opens to its members. [The rules](007-sentinel.md#one-cause-one-row) are fixed, and when they are
unsure they don't merge. A row has the highest grade of its members. It holds several problems, so it
says "4 together", and the counts count 4.

### Check Now

garimpo looks for problems every 5 minutes. **Check now** in the inbox does it at once: it runs the
Sentinel sweep and the sweep of CI insights side by side, and then says what each found. When one
fails, the other's result still counts, and the inbox names the one that failed and why. A paused
Sentinel is skipped, and the inbox says so. Without a `sentinel.toml` it still checks the probes and the
test results of each project.

Beside the button, the inbox says when garimpo last checked. That is the older of the two sweeps, so a
source that stopped can't hide behind the other. When the last sweep of a source failed, on schedule or
by hand, the inbox names it and says since when until that source works again. Both are kept in
`source_checks`, one row for each source.

`/inbox/checks` is the quiet page behind it. Nothing on it waits for a person, except the changes that
Learning suggests:

- when each source was last checked, and what failed
- whether Sentinel is paused, and why
- [its budgets](007-sentinel.md#4-triage-plan-against-the-ledger), and how much of them is used
- the plan of its last sweep: what it suggested, kept and held, with each reason
- [Learning](007-sentinel.md#6-learn-how-your-answers-teach-sentinel)

### One Page for Each Item

A finding, an insight and a suggestion open the same page, at `/inbox/<kind>/<id>`.
[The old addresses](#old-addresses) redirect to it. From top to bottom:

1. The goal and the kind, with arrows to the previous and the next item of the same tray.
2. The grade, the goal, the state and the date issued.
3. A title, then **What is wrong**, **Why it matters** and **What to do**, each in a sentence or two.
   What to do is the recommended solution. When garimpo has none, it says so and says what to look at
   first.
4. **Archive**, **Useful** (a heart) and, for a finding, **Snooze**. A muted finding has **Unmute**
   instead.
5. Three tabs:

| Tab | Shows |
| --- | --- |
| **Solutions** | One to three solutions, the recommended one first. The runbook of an alert is the first one, with its steps as a numbered list and a button that copies each command |
| **Activity** | Each sweep that changed the item, its grade changes, what an investigation checked, who acted, the issue and the pull request |
| **Evidence** | The chart with its limit, then one line for each source, with its link and age. Queries, labels and raw log lines are folded under **Technical detail**. |

A **solution** has a title, a summary, three tags and a prompt. The color of a tag says whether it is
good or bad for the person: a high impact is green, and a high risk is red. The tag always says it in
words too. A second or third solution is there only when it is a real alternative.

The **prompt** is the text of the issue, written so that an agent that has seen nothing of this can
work from it: the problem, the evidence, where to look, what to change, how to know that it worked,
and what not to touch. A person can edit it and copy it. **Start** files exactly the text on the
screen, with the ending that the page shows. Nothing is filed or run before that click. When Start
isn't possible, the page says why and the prompt can still be copied.

| Item | Where its solutions come from |
| --- | --- |
| Finding | [An investigation, the model call that explains it, or garimpo's own rules](007-sentinel.md#solutions) |
| Insight | The options that garimpo's rules or the analyst gave it |
| Suggestion | The options of the loop's agent |

**Archive** asks why: *not worth it*, *expected* or *wrong*, with an optional note. It mutes a
finding and dismisses an insight or a suggestion. The reason, the heart, the start, the snooze and the
unmute are kept in `inbox_deeds` with who did it, and are written to the audit log. Sentinel
[learns from them](007-sentinel.md#outcomes).

After an insight or a finding has an issue in a repository that is a project, the `track-suggestions`
cron also looks for the pull request that closes it, and Activity shows it.

### Did the Fix Work?

A merge doesn't prove a fix. After a person starts a solution, garimpo waits until the fix runs, reads
the same signals again, and says whether the problem is gone. It only reads. It writes on GitHub only
when a person clicks.

**The plan is fixed before the fix.** The page shows it before **Start**, and Start stores it with the
values of that moment. Each check has a query, a limit and the value at the start. A person can change
a limit, leave a check out, add one, or watch for longer, from 1 to 30 days. An edit is refused when
the plan on the server changed since the page was opened.

| Check | From | Says |
| --- | --- | --- |
| The problem | The finding's own query and limit, whether Sentinel still reports it, each signal that a suggestion cites, or garimpo's measurement for an insight | Whether it is gone |
| Extra ones | The solution or a person: PromQL, LogQL, one SQL query, or the name of a [saved query](../integrations.md#saved-queries) | Whether it is gone |
| Guards | Error lines, restarts, pods that weren't ready for 10 minutes, unhealthy Argo CD apps | Whether something else broke |
| Use | Normal log lines in a day, against the day before the deploy | Whether enough happened to prove anything |

A cited signal is fixed when it is at least 20% better than the cited value. Lower counts as better
unless the loop's agent said otherwise, and the plan says so.

The sign of use reads at most 100 log lines from each hour of the day, so a day is at most 2,400
lines. Counting all lines of a project with many logs takes longer than the 15 seconds that a check
gets. This way the time doesn't grow with the logs, and a quiet project still has an exact count.

**It waits for the deploy, and not for the merge.** The pull request that closes the issue gives the
merge commit. The cluster's metrics give the versions that run: the `sha` label of
`kube_pod_container_info`, or else the tag of the image. GitHub says whether a version contains the
commit. The fix is deployed once every pod of a deployment has it. The plan of a CI change or a flaky
test starts with the merge, because nothing is deployed.

- When garimpo can't tell which version runs, or 6 hours pass with no deploy, the item says so and
  waits for a person to press **Check now**. That press counts as the deploy.
- A rollback ends the round. The checks start over with the next deploy.
- A later deploy doesn't end the watch. The timeline shows it, and a "Worse" names it.
- After 30 days with no deploy, or 90 days with no merge, the verdict is "Can't tell".

**"Worse" compares with just before the deploy.** The value that raised the finding, or the one from
Start, can be days older than the deploy, and what happened in between isn't the fault of the fix. The
page shows both values.

- garimpo notices a deploy up to 5 minutes late, or up to an hour late after 3 days. So it asks the
  metrics, logs and traces for a past moment: 5 minutes, 15 minutes, 1 hour or 3 hours before it
  noticed the deploy, the first one at which no pod had the fix. It never goes back further than the
  merge, because the fix can't run before that.
- For an insight it measures the days before the merge, as many as the insight reflects on. With
  fewer runs in those days than the insight needs for its own verdict, there is no such value.
- A SQL query can't be asked about the past. garimpo runs it when it sees the merge and then each hour
  until the deploy. A value that is over 2 hours old at the deploy doesn't count. A change that takes
  effect with its merge has no such wait, so its SQL checks are never "Worse".
- Whether Sentinel reports the problem is only a yes or a no, so that check is never "Worse".
- There is no such value when someone pressed **Check now**, when the source didn't answer, or when the
  fix already ran at all of those moments. Then a check of the problem can still say "Not fixed", but
  not "Worse", and a guard over its limit says "Can't tell".

**When it reads.** The `check-fixes` cron looks each minute for what is due. One look reads each check
at most once, and the rest waits for the next minute. garimpo reads 10 minutes after the deploy, after
1 hour, and at the end: 24 hours, or longer when a query looks further back or an insight needs more
days. A check counts only when its whole window is after the deploy. Whether Sentinel still reports the
problem counts 75 minutes later, after its next slow sweep. Everything is in Postgres, so a restart
loses nothing.

The checks of the problem give their verdict only at the end, because some values change once a day. A
guard that breaks ends the watch at any reading, because a person needs that news at once.

| Verdict | When | Then |
| --- | --- | --- |
| **Fixed** | At the end, no check of the problem is over its limit, and there was enough use | **Done**, with the values before and after |
| **Not fixed** | At the end, one still is | **Needs you**, one grade higher, with what was tried |
| **Worse** | At the end, the problem grew by over 25% since just before the deploy. At any reading after its window, a guard broke that was fine just before the deploy | **Act now**, naming the pull request to roll back. garimpo rolls nothing back |
| **Can't tell** | At the end, data is missing or there was too little use | **Needs you** |

Silence proves a fix only when a second query shows that the data still arrives. A source that was
removed, a scope that changed, a spent budget and a query that fails all read as "not read", with the
reason, and never as zero.

**After the verdict** a person can overrule it, post the result as a comment, or reopen the issue. After
"Not fixed" or "Worse", the solutions that were tried are gone from the page, and the prompt of the
others lists them under "Already tried". Starting one of them reopens the same issue, adds the new
prompt as a comment, and begins a new watch. Starting another solution while a fix is still being
watched ends that watch with "Can't tell".

The [kill switch](007-sentinel.md#kill-switch) also stops the comment and the reopening for a finding.

A comment on an issue in a public repository has the verdict and a link, and no values.

What garimpo can't see:

- Items that weren't started from their page, such as an issue that Sentinel filed by itself, have no
  plan. **Check now** makes one, and the page says that the values before are missing or too late. Its
  verdict is never "Worse".
- An alert rule that someone deleted in Grafana looks like an alert that stopped.
- It reads the cluster only through its metrics, and never through the Kubernetes API.

### Limits and Failures

- Each source loads by itself. When one fails, the others still show, and the page names the one that
  is missing. When all three fail, the page is an error.
- The inbox reads up to 2,000 active and 1,000 finished items of each kind, and says so when there are
  more.

## Screens

| Route | Shows |
| --- | --- |
| `/loops` | Home screen: one card per virtual built-in loop (**Reliability**, **CI speed and tests**) and custom loop across enabled projects, with health status, 14-day sparkline, state counts, top 3 items with **Start**, and URL-backed filters and sorts |
| `/loops/reliability` | Built-in **Reliability** loop detail (per project or cross-project): findings by tray, Sentinel sweeps and suggestion budgets, and the **Learning** tab |
| `/loops/ci-speed` | Built-in **CI speed and tests** loop detail (per project or cross-project): CI insights by tray and check status |
| `/inbox` | [The inbox](#the-inbox): the unified cross-project queue with its four trays, Act now lane, and group cards |
| `/inbox?group=<key>` | One group with all its rows |
| `/inbox/checks` | [The last sweeps, Sentinel's budgets and plan, and Learning](#check-now) |
| `/projects/<slug>/loops` | The project's context, its loops with their last run, and the templates for a new one |
| `/projects/<slug>/loops/<loop>` | The loop's suggestions in tabs by lifecycle, its runs with tokens and cost, and its settings |
| `/inbox/<kind>/<id>` | [The page of one item](#one-page-for-each-item). A design suggestion also has [a canvas](010-design-canvas.md) |

- A row is a state icon, the title, the age and, on hover or focus, **Start**. Under the title it names
  the recommended fix, or for problems with one cause what garimpo knows about it. **Start** opens the item where its issue text is read and filed. The details of a row hold the reason of its
  grade, its state in words, its members and the control to change the grade.
- One search box covers titles, subjects, projects, loops and probes. The filters are tray, project,
  kind (the source), grade and state. They are in the address, so a filtered inbox can be linked.
- Quick Jump (`Cmd/Ctrl+K`) searches sections, loops, suggestions, findings, insights, runs, and
  projects by title and numeric ID from any page.
- Each page defines its keyboard shortcuts in one place read by both the handler and the `?` dialog.
  On `/loops`, `j` and `k` move across loop cards, `s` stars or unstars the focused loop, and `Enter`
  opens it. The inbox works from the keyboard: `j` and `k` move, `Enter` opens, `/` searches, `?`
  lists the shortcuts. Each row is also a plain link. On an item's page, `j` and `k` open the next
  and the previous item, and `1` to `3` go to a solution.
- Times are relative on every page, with the exact time in São Paulo on hover. Numbers in titles are rounded for people.
- A grade has an icon and a word, and never only a color. Text meets WCAG AA in the light and the dark
  theme, which follow the system setting.
- The tabs of a loop wrap on a phone, and the cards stack. States have a label and not only a color.
- Each page has its empty, loading and error states. An empty one says what to do next.

### Old Addresses

The Insights and Sentinel pages are gone. Issues, alerts and bookmarks still link to them, so their
addresses redirect to the virtual built-in loops (while preserving deep item links):

| Old address | Opens | Filters that stay |
| --- | --- | --- |
| `/insights` | `/loops/ci-speed` | `project`, and `stage` as the tray and state. `dismissed=1` opens **Done** |
| `/insights?focus=<id>` | The insight's page | |
| `/sentinel` | `/loops/reliability` | `project`, and `state` as the tray and state |
| `/sentinel/<fingerprint>` | The finding's page | |
| `/sentinel/learning` | Learning on `/loops/reliability?tab=learning` | |
| `/suggestions/<id>` | The suggestion's page | |

The inbox has no filter for the kind of signal, the severity or the page of the old lists, so those are
dropped.

## Slices

The first slice shipped the whole path with one template, "Trustworthy tests": model, runs, inbox, Start,
tracking and a Reflect that a person fills in. The next one put Sentinel findings and CI insights in
the inbox ([#637](https://github.com/lorenzolfm/garimpo/issues/637)), and then gave the three kinds one
page with solutions and a ready prompt ([#638](https://github.com/lorenzolfm/garimpo/issues/638)). Then
came [the check after the deploy](#did-the-fix-work)
([#639](https://github.com/lorenzolfm/garimpo/issues/639)), which also measures the signals that a
suggestion cites ([#600](https://github.com/lorenzolfm/garimpo/issues/600)).

Later slices, each an issue of its own:

- Hand a started suggestion to lune from garimpo
  ([#601](https://github.com/lorenzolfm/garimpo/issues/601))
- Files and skills in a project's context
  ([#602](https://github.com/lorenzolfm/garimpo/issues/602))

Already planned: learning beyond the prompt
([#590](https://github.com/lorenzolfm/garimpo/issues/590)) and more data to read
([#595](https://github.com/lorenzolfm/garimpo/issues/595)). [The design canvas](010-design-canvas.md)
([#596](https://github.com/lorenzolfm/garimpo/issues/596)) and [the templates](011-loop-templates.md)
([#597](https://github.com/lorenzolfm/garimpo/issues/597)) build on this model.
