# CI insights

The sweep ranks CI suggestions by estimated minutes lost per week. Each needs at least
five samples and ten minutes of weekly impact from the last 7 days. The daily trend covers
the whole sweep window, 30 days by default. A sweep window shorter than 7 days also shortens
the period that confirms a card. The sweep multiplies the estimated minutes in that period by
seven and divides by its length in days. Estimates can overlap, so adding the cards together
can overstate savings.

The evidence names the dates that its numbers cover. The metric beside it is the value that
the card was raised on, with its own dates, and follow-up compares against it.

- **Queue wait** counts distinct runs and sums first-attempt job waits after dependencies
  finish. A fleet p95 of at least one minute triggers the check. The card lists projects
  with waits of at least one minute, configured and blocked online slots, and up to three jobs with
  the longest overlap during the longest wait. Overlap alone cannot prove saturation.
- **Slow checks** use the median time above a five-minute budget times completed jobs.
  The card compares the first and last daily p95 with samples. It names the longest
  timed Cargo step found in sampled logs or identifies missing timing data.
- **Flaky checks** need at least five evaluated commits and a failure-then-pass rate of
  at least 5%. The estimate charges one median check duration per flaky commit. The failure
  and the pass must share the check, head commit, event and base commit, because a run with
  another event or base can do different work. Earlier attempts of a run count too, from the
  release that began keeping their outcomes.
- **Cargo cache misses** require five distinct runs that each rebuilt at least five
  external crates after restoring artifacts. The estimate projects the sampled build
  time, including zero for scans without misses, over successful runs of the check.
  Cargo reports whole commands, so the time includes work beyond dependency rebuilds.
  Follow-up compares whole-job p95 with the original whole-job p95.

The sweep reads up to eight recent successful runs for each of up to 16 checks per
project, scanning up to 64 log chunks and 512 KiB from the successful attempt.
Missing or truncated logs can hide expensive steps or cache misses.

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

- It expires when at least five recent samples no longer confirm it.
- It stays open with a note when the last 7 days have fewer than five samples. Its evidence
  keeps the numbers and dates from the last sweep that confirmed it. No new card is raised
  from so few samples. A Cargo cache card also stays open when the sweep reached its limit of
  16 checks before reading the logs of that check.
- It expires when the project's latest complete runs no longer include the check, and no new
  card is raised for that check.

A complete run passed or failed after its evaluation succeeded, so it lists every check. The
sweep looks back at least 30 days. For each trigger event it takes the latest complete run on
the default branch and on the three other refs that ran most recently. A check counts as
removed only when none of those runs has it, so one pull request that deletes a check does not
hide it while other refs still run it. Without a complete run, no check counts as removed. Fuzz
and mutation batch jobs never count as removed because their runs list only scheduled targets.

**Show dismissed and expired** includes the reason and the original evidence. A recurrence
links to the previous occurrence. Explicit dismissal keeps suppressing the same problem.
Manual insights and suggestions linked to GitHub issues retain their existing lifecycle.
