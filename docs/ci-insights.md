# CI insights

The sweep ranks CI suggestions by estimated minutes lost per week. Each needs at least
five samples and ten minutes of weekly impact from the last 7 days. The daily trend covers
the whole sweep window, 30 days by default. A sweep window shorter than 7 days also shortens
the period that confirms a card. The sweep multiplies the estimated minutes in that period by
seven and divides by its length in days. Estimates can overlap, so adding the cards together
can overstate savings.

The queue, slow-check, shared-derivation and cache cards all count how much later runs finished,
so their order compares the same thing. See [Time that a check costs](#time-that-a-check-costs).

When the duration of a check or the queue delay changed clearly within those 7 days, the estimate
uses only the runs since the change. See [Recent changes](#recent-changes).

Each card is about one thing. Its title names the check, the target, the build or the function, and
says what is wrong with it. It offers two or three options, the recommended one first, and rates
each by impact, scope and risk. A card that says "at most" has no better estimate than an upper
bound. Texts round numbers for people, such as "about 39 h lost a week". The metric, the query and
the raw values are in the technical detail of the evidence, which the page folds.

The sweep writes the text of an open card again each time that it confirms the card. A card that has
an issue, or that no sweep confirms, keeps its stored text. The inbox still shows an older title and
estimate in the current words. It shows older options as they are, without a risk.

The evidence names the dates that its numbers cover. The metric beside it is the value that
the card was raised on, with its own dates, and follow-up compares against it.

- **Queue wait** covers the whole fleet. A p95 of at least one minute over first-attempt job
  waits, after dependencies finish, triggers the check. For each finished run, the sweep replays
  its jobs without their waits and counts how much earlier the run would have finished. Jobs that
  wait at the same time count once, and a wait that another job hides counts as zero. The card
  lists projects with waits of at least one minute, configured and blocked online slots, and up
  to three jobs with the longest overlap during the longest wait. Overlap alone cannot prove
  saturation.
- **Slow checks** have a median above five minutes over the runs that did work. The estimate is
  the time that the check alone held runs open. The card shows how often the check finished last,
  how long a typical run takes, and how many runs had nothing to build. It compares the first and
  last daily p95 with samples, and names the longest timed Cargo step found in sampled logs or
  identifies missing timing data. Fuzz and mutation runs never count as slow checks, because they
  use all the time that their slot gives them.
- **Shared derivations** replace the cards of slow checks that spend most of their time on one
  derivation that another job in the run also needs. See
  [Shared derivations](#shared-derivations).
- **Flaky checks** need at least five evaluated commits and a failure-then-pass rate of
  at least 5%. The estimate charges one median uncached duration per flaky commit, the time of one
  rerun. The failure and the pass must share the check, head commit, event and base commit,
  because a run with another event or base can do different work. Earlier attempts of a run
  count too, from the release that began keeping their outcomes. The card goes away before the
  flakes leave the 7 days when the check [stopped flaking](#checks-that-stopped-flaking).
- **Cargo cache misses** require five distinct runs whose commands together rebuilt at least
  five external crates after restoring artifacts. See [Cargo cache misses](#cargo-cache-misses).
  Follow-up compares whole-job p95 with the original whole-job p95.

The sweep reads up to eight recent successful jobs for each of up to 16 checks per project,
scanning up to 64 log chunks and 512 KiB from the successful attempt. It starts with the checks
that took the most time, and skips cached jobs and jobs of unfinished or cancelled runs. Missing
or truncated logs can hide expensive steps, shared derivations or cache misses.

## Time that a check costs

A check delays a run only while it is the last one running. Its cost in a run is its finish time
minus the finish time of the next check, and never more than its own duration. It is zero when
another check finished at the same time or later. Only runs that passed or failed count.

A job counts as cached when its Nix output existed at evaluation, or when a successful Nix build
ended within one second because another job had already built the output. The typical duration
leaves cached jobs out. The follow-up metric is still the p95 over all jobs of the check.

## Recent changes

A fix or a regression makes the earlier runs of the period misleading. For each check, the sweep
orders the durations of its passed, uncached runs by start time and looks for the point that best
separates slower runs from faster ones. The point counts as a change when all of these hold:

- At least five runs came before it and at least eight after it. Two or three fast runs among slow
  ones change nothing.
- The medians before and after it differ by at least 30 seconds, and the higher one is at least
  1.5 times the lower one.
- Comparing every earlier run with every later run, the pairs that moved in the same direction
  outnumber the others by at least 70% of all pairs. A few slow runs from branches without the fix
  do not hide it.

After a change, the sweep looks for another one in the runs that followed, and uses the latest.
When it finds none, it looks again in the newer half of the runs, so a check that was slow for a
while and is fast again counts as changed.

The slow-check, shared-derivation and cache cards then take their typical duration and p95 from the
runs since the change. The estimate averages the cost of those runs and projects it over all the
runs of the period. The card shows both medians and when the change happened, and its baseline
starts there. A shared derivation card follows the slowest of its checks. The sampled logs are
always newer than the change, because the sweep reads at most eight per check.

A check that got faster loses its card when the recent estimate is under ten minutes per week, and
a check that just became slow gets one without waiting for its median over 7 days to rise.

The queue card applies the same rules to the delay of each run across the fleet, and needs the
change to be at least one day old, so a quiet or busy evening does not count.

## Checks that stopped flaking

After a fix, the sweep counts the commits on which the check ran and passed since its last flake.
Cached passes do not count, because nothing ran. When the check would have passed that often by
luck with less than 5% probability, it raises no card, and an open card expires with that number.

The probability allows for how few commits the earlier rate comes from. A check that flaked on 4 of
20 commits needs 16 passes in a row, and one that flaked on 10 of 200 needs 62. A single flake among
20 commits says little about the rate, so it needs 72. A new flake starts the count again.

## Shared derivations

Nix lists the derivations that a job needs before it builds them. When two jobs of a run share a
Nix store and need the same one, the first builds it and the others wait without any output. The
sweep times each build from the line that starts it to its last line of output, and looks for a
derivation that fills more than half of a job.

When that holds in most of the sampled logs of a check, and another job listed the same
derivation, the card names the derivation and the jobs that need it. The jobs that spend most of
their time on it count as one check, so a lead of a few seconds between them does not hide the
cost. Each run counts at most the build time of the derivation, projected from the sampled runs
to all uncached runs.

Otherwise, or when the shared cost is too low for its own card, the card stays with the check. Its
evidence names the derivation that takes most of its time and any jobs that share it, or says that
the sampled logs cannot show one. That happens when the job that built the derivation was not
sampled, when another run built it, or when the build printed nothing.

## Cargo cache misses

The sweep records every Cargo command that finished after a derivation restored its artifacts,
with its package selection and its counts of external and workspace crates. The card shows how
many commands rebuilt external crates, the total number of commands, and the commands with the
most rebuilds in the latest affected run.

Cargo reports the time of a whole command, including workspace crates. The sweep takes the cost
of the rebuilds from the first of these that applies:

1. **Measured**: the time above the median of comparable commands in the project's sampled logs
   that rebuilt no external crates. A comparable command has the same subcommand, packages,
   targets, features and number of workspace crates. `check` and `clippy` generate no code for
   the crates that they check, so they also compare across profiles and target platforms. Other
   subcommands need the same profile, target platform and configuration.
2. **Estimated**: the command's time multiplied by the share of external crates among the crates
   that it built. Crates take different times to build, so this can be too high or too low.
3. **Upper bound**: the whole time, when the command built no workspace crates to split it with.

The estimate sums the costs of a run, up to the time that the check held the run open. It counts
zero for scans without misses, and projects the result over the uncached successful runs of the
check. Measured and estimated costs decide the rank. When they stay under ten minutes per week and
the upper bounds raise the total above it, the card says "at most" and ranks below every CI card
with a measured or estimated cost.

The recommended option depends on how the commands that rebuilt differ from the commands of the
same derivation that rebuilt nothing:

- Another package or target selection with the same profile, target platform and configuration:
  prepare the dependencies for these packages too, in the deps derivation. Each selection resolves
  its own features. Misses from several selections get the same advice when no command reused the
  cache.
- Another profile, target platform, configuration or set of features: use the build settings of the
  deps derivation.
- Only another subcommand, or nothing to compare with: prepare the dependencies for these commands
  too, in the deps derivation.

A command with the same profile, target platform and configuration counts as reusing the cache
only when it ran before the rebuild, because a later one can reuse what the rebuild produced.
When a run has several causes, aligning is recommended only when it accounts for more rebuilt
crates than the others together.

## Why jobs failed

Each job that failed keeps one cause. The run page and `get_run` in [MCP](mcp.md#get_run) show it with
the log line that gave it, also for each earlier attempt that was retried,
`garimpo.jobs.completed` has it as the label `failure.cause`, and
`/performance` shows the failed runs of each day by cause.

| Cause | What it means |
| --- | --- |
| `code` | The build, test, lint or check itself failed. |
| `deploy` | The hand-off of a deploy failed, such as a pull request that didn't merge in time. |
| `infrastructure` | The worker, its Nix daemon or its machine failed: a lost lease, a preempted slot, no memory or no disk. |
| `network` | GitHub, a registry, a binary cache or a flake input didn't answer, answered HTTP 5xx, or refused for a rate limit. |
| `timeout` | The job reached its time limit. |
| `dependency` | A job, or a derivation in the same build, failed because one that it needs failed. |
| `unknown` | No pattern matched. The line is the last one of the log that isn't from the worker. |

A run counts once, under the cause of its root: `dependency` only when none of its jobs has another
cause. When root jobs failed for different causes, the first one in the table counts. A step with
`allow_failure` never gives the run its cause. A failed run with no cause yet counts as `unknown`.

An `infrastructure` or `network` failure is [retried by itself](worker.md#automatic-retries), so it
fails the run only when the retries fail too. A wrong pattern can therefore run a failed test again,
or leave a lost worker without a retry.

The state of a job gives its cause when it says enough: lost, preempted, timed out, crashed, refused
for a missing secret, or cancelled because of a job it needs. For a job that ended as `failed`,
garimpo reads the summary and the last 64 KiB of the log of that attempt when the job completes. The
last line that matches a pattern of `ROOTS` decides, then the first pattern of `FALLBACKS` that
matches any line. The stored line is redacted.

To add a pattern, in `features/src/failures.rs`:

1. Add it to `ROOTS`, or to `FALLBACKS` if the line only says that something failed. Write its parts in
   lowercase. Use `by_the_job` for lines that the step or Nix prints itself, and `anywhere` for lines
   that a build prints too. Tests print network errors of their own, so a network pattern is rarely
   `anywhere`.
2. Add a real log line to `LINES` in the tests, without names, tokens or addresses. A test fails while
   a pattern has no line.
3. Raise `PATTERNS_VERSION`. The `reflect-insights` cron then reads the failures of the last 90 days
   again, 512 every 5 minutes, newest first. The counter keeps the causes it already counted.

This lists what to add next:

```sql
SELECT failure_line, count(*)
FROM jobs
WHERE failure_cause = 'unknown' AND finished_at >= now() - interval '14 days'
GROUP BY failure_line
ORDER BY count(*) DESC
LIMIT 20;
```

### Runs that a retry saved

`job_retries` has one row for each failed attempt that was retried, with its cause, its worker and
why it ran again. This counts the runs of the last 3 days that turned green only because of
[automatic retries](worker.md#automatic-retries), and the runs that still failed on a cause that
garimpo retries:

```sql
SELECT
  count(*) FILTER (WHERE r.state = 'succeeded' AND t.automatic > 0 AND t.manual = 0) AS saved,
  count(*) FILTER (
    WHERE run_failure_cause(r.id, r.state) IN ('infrastructure', 'network')
  ) AS still_failed,
  count(*) AS finished
FROM runs AS r
CROSS JOIN LATERAL (
  SELECT
    count(*) FILTER (WHERE a.kind = 'automatic') AS automatic,
    count(*) FILTER (WHERE a.kind = 'manual') AS manual
  FROM jobs AS j
  JOIN job_retries AS a ON a.job_id = j.id
  WHERE j.run_id = r.id
) AS t
WHERE r.finished_at >= now() - interval '3 days';
```

A run that failed for a retried cause was out of retries, or had a step that isn't safe to run again.
When the budget or the step was the reason, the summary of the job says so.

## Fuzz targets

Each sweep reads the latest ten finished runs of every fuzz target. A finished run succeeded,
failed, crashed or timed out.

- **Crash rate** needs three finished runs, of which at least 20% crashed. A run counts as crashed
  when it ended as crashed or recorded a crash, acknowledged or not. A run that hit its time limit
  without a crash does not count.
- **No work** is raised when the latest three or more runs of an enabled target timed out or failed
  without recording any executions. This usually means that the fuzzer never started. A run that
  fuzzed until its time limit recorded executions, so it does not count. Each project has one card.
  It names the targets and says how their runs ended. Its metric is the share of runs without work
  across the sampled runs of all enabled targets.
- **Stuck targets** and **slower targets** have one card each per project. See
  [Stuck and slower targets](#stuck-and-slower-targets).

Follow-up counts runs by the same rules, so a run that only timed out does not look like a crash.
It reads the project's latest 500 fuzz jobs, so on a busy project it can cover less than the whole
follow-up window.

### Stuck and slower targets

A project has at most one open card for its stuck targets and one for its slower ones. Each lists
every such target with its numbers, the worst first. The sweep reads up to 30 finished runs of each
enabled target, out of the project's latest 500 fuzz jobs, and writes the list again each time. A
target leaves the card when a later run no longer confirms it, or when someone disables it.

A target is **stuck** when its latest runs all ended with the same number of coverage edges, and at
least three of them had 10,000 executions or more. A run without a coverage number changes nothing.

A target is **slower** when all of these hold for its latest two or more runs in a row:

- Each ran at most 70% of the usual speed: the median of the three to eight runs before them.
  Targets that usually do less than 100 executions per second don't count.
- None reached more coverage edges than those earlier runs did at normal speed. Better seeds reach
  deeper code, which is slower, and that is what fuzzing is for.
- Each kept at most 70% of the speed that the project's other targets kept in the same CI run. On a
  busy machine every target slows down, and none is listed. A project with one enabled target has
  nothing to compare with, so this rule doesn't apply to it. In other projects, a run of one enabled
  target alone doesn't count.

Crashed runs end early, so their speed doesn't count. A target that stays slow leaves the card once
the sweep reads too few runs from before the drop, because the lower speed is then the usual one.
That takes about 25 runs, or fewer when the project has more than 16 targets, because they share the
500 jobs.

The metric of both cards is the share of enabled targets that are on the card. Follow-up measures it
again with the same rules, over the targets that ran in its window.

Dismissing one of these cards also hides the targets that would join it later.

Until [#667](https://github.com/lorenzolfm/garimpo/issues/667), each target had its own cards for a
stagnant corpus and for a drop in speed. The next sweep closes the ones that nobody started, which
isn't a dismissal. Started cards keep their issue, their history and their follow-up.

## Findings of Sentinel

The sweep makes no card from a Sentinel finding, because the finding is already in the inbox. It used
to, and it closes the old cards that nobody started: they expire, so they don't count as dismissed.
Cards that someone started keep their issue and their follow-up. See
[One Problem, One Item](design/009-loops.md#one-problem-one-item).

## History and ownership

A full sweep combines queue samples across up to 256 enabled projects. A larger fleet
returns an error before any cards change. Project sweeps leave the fleet card alone.
The affected project with the lowest database ID owns the initial GitHub handoff.
The owner stays fixed while the card is active. Each affected
project's filter includes the card, and follow-up measurements cover the fleet.

Fleet handoffs keep project lists, worker names and overlapping job identifiers inside
Garimpo. The GitHub issue includes aggregate capacity and wait statistics. A handoff
reserves the card for five minutes so a concurrent sweep cannot change or expire it
while GitHub creates the issue. A failed request releases the reservation.

Each applicable sweep checks every unfiled CI suggestion again:

- It expires when at least five recent samples no longer confirm it. The reason says so when the
  check got clearly faster.
- It stays open with a note when the last 7 days have fewer than five samples. Its evidence
  keeps the numbers and dates from the last sweep that confirmed it. No new card is raised
  from so few samples. A Cargo cache or shared derivation card also stays open when the sweep did
  not read the logs of its check.
- A slow-check card expires when a shared derivation card covers its check.
- It expires when the project's latest complete runs no longer include the check, and no new
  card is raised for that check.

Cards for fuzz targets follow their own rules. They expire when the latest finished runs no longer
confirm them, and stay open with a note when too few finished runs remain to check: fewer than
three, or five for the card of slower targets. A crash-rate card also expires when none of the
remaining runs crashed. The cards of stuck and slower targets expire when no target is left on them.

A card that was filed as a GitHub issue follows the same rules, but it is **resolved** instead of
expired. It leaves the list when recent runs no longer confirm the problem, and records when and
why. The state of the issue does not matter, because a fix often merges without closing it. Garimpo
does not close the issue or comment on it.

Resolving does not end follow-up. After the issue closes, a resolved card still moves through
tracking to improved, no change or worse, and the result still counts for the ranking. When the
problem comes back before that result, the card returns to the list. After it, a new card links to
the old one.

A card without a sweep rule, such as a manual or mutation card, is resolved when follow-up finds
that its metric improved. It returns when the weekly check finds that the metric got worse. The
performance page keeps showing resolved cards, so its charts still mark the changes.

A complete run passed or failed after its evaluation succeeded, so it lists every check. The
sweep looks back at least 30 days. For each trigger event it takes the latest complete run on
the default branch and on the three other refs that ran most recently. A check counts as
removed only when none of those runs has it, so one pull request that deletes a check does not
hide it while other refs still run it. Without a complete run, no check counts as removed. Fuzz
and mutation batch jobs never count as removed because their runs list only scheduled targets.

**Done** in [the inbox](design/009-loops.md#the-inbox) lists the resolved, expired and dismissed cards,
with the reason and the original evidence. Explicit dismissal keeps suppressing the same problem.
Manual insights and suggestions linked to GitHub issues never expire, but they can be resolved.
