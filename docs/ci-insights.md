# CI insights

The sweep ranks CI suggestions by estimated minutes lost per week. Each needs at least
five samples and ten minutes of weekly impact. The default window is 30 days. The sweep
multiplies the estimated minutes in the window by seven and divides by the window length
in days. Estimates can overlap, so adding the cards together can overstate savings.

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

An unfiled CI suggestion expires when the next applicable sweep no longer confirms it.
**Show dismissed and expired** includes the reason and the original evidence. A recurrence
links to the previous occurrence. Explicit dismissal keeps suppressing the same problem.
Manual insights and suggestions linked to GitHub issues retain their existing lifecycle.
