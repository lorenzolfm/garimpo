# Loop Templates

A **template** is a starting point for a [loop](009-loops.md). It has an objective, the data the loop
reads, a budget, what its evidence must show, and how its options are framed. garimpo has 14, for the
product, its growth and its engineering.

This document specifies them ([#597](https://github.com/lorenzolfm/garimpo/issues/597)).

## The Templates

They live in `features/src/loops/templates.rs`. The project's Loops page lists them, and one click
fills the form in.

| Template | Asks | A suggestion must cite |
| --- | --- | --- |
| **Product** | | |
| UX review | Where do people hesitate, get lost or give up? | A page of the product |
| Accessibility | What fails WCAG 2.2 AA? | The exact element |
| Web performance | What makes pages slow? | A measure of a page, or a signal |
| Better page | How could this one page be better? | See [the design canvas](010-design-canvas.md) |
| **Growth** | | |
| Competitor parity | Where are named competitors ahead? | A page of each side, and a table |
| Marketing and growth | Do the right people find it, understand it and start? | Anything garimpo can check |
| Product analytics | What changed in how people use it? | A signal, drawn as a chart |
| Content and copy | Is every text clear, consistent and natural? | The element with the text |
| **Engineering** | | |
| Trustworthy tests | Which tests are flaky, slow or misleading? | A run |
| Reliability | What breaks, or is about to? | A signal |
| Security | What makes it easy to abuse? | Anything garimpo can check |
| Code health | Which code costs the most to change? | A run |
| CI speed | What makes a push wait? | A run |
| Alert quality | Which alerts are noise, and what goes unnoticed? | A signal |

garimpo drops a suggestion that lacks what its template asks for, and lists it with the reason. It
checks that the evidence is there and correct. Whether it supports the claim is for a person to judge.

A loop keeps its template for good. Its objective, budget, reads and pages can change, as long as the
loop can still give the evidence that its template asks for. A loop that starts blank has no template
and works as before.

### What They Can't See Yet

- **The project's database.** Product analytics and funnels use metrics and logs. If a project
  doesn't measure a step, the agent is told to suggest measuring it. Saved queries come with
  [#595](https://github.com/lorenzolfm/garimpo/issues/595).
- **Pages behind a login**, and pages that need a click to reach.
- **The code.** An agent sees what CI, the signals and the pages show.

## Pages

A loop can have up to 8 pages: its own, and those of competitors. On each run, the runner opens every
page in a headless browser, at 1280 × 800 and at 390 × 844, and gives the agent:

| What | How |
| --- | --- |
| A screenshot of each size | Up to 3,000 pixels tall |
| Measures | TTFB, FCP, LCP, CLS, load, blocking time, requests, kilobytes by type, elements |
| Accessibility findings | garimpo's own checks, and axe-core if the runner has it |
| Search and social findings | Title, description, canonical, card, structured data, sitemap |
| Security headers and broken requests | From the answers that the browser got |
| The texts of the page | Up to 60 elements, each with an id |

The agent cites a page by its number and size, and may name a finding or an element by id and a measure
by value. garimpo refuses an id that the page doesn't have, and a value that is more than 5% off. Only
the screenshots that a kept suggestion cites are stored.

A page that can't be read is reported to the agent, and the run goes on. The run fails when none of
the project's own pages can be read.

**The measures come from one visit, without throttling, from the runner's network.** They show what is
heavy, and which page is worse. They aren't what a phone on a slow network sees, and they aren't
field data. Lighthouse isn't used: the browser gives the same measures, without another program to
keep up to date.

**Automated checks find only some accessibility problems.** The agent also looks at the screenshots,
but a person with a screen reader finds more.

What a page says is untrusted, like a log line. The agent has no tool that writes, and a person reads
each issue before it is filed. The pages of competitors are only opened, twice for each run, like a
person would. Suggestions never copy their text or art.

These loops need [a runner with a browser](../analyst.md#pages-need-a-browser). Without one they wait
in the queue.

## Set Up Projects From a File

`garimpo admin loops apply` reads a TOML file on stdin and adds its context, pages and loops:

```toml
[[projects]]
slug = "shop"

[[projects.context]]
kind = "instruction"
title = "Tone"
body = "Plain and warm."

[[projects.pages]]
url = "https://shop.example/"
label = "Home"

[[projects.pages]]
url = "https://rival.example/"
label = "Rival"
competitor = true

[[projects.loops]]
template = "ux-review"

[[projects.loops]]
template = "competitor-parity"
cadence = "manual"
```

| Field of a loop | Default |
| --- | --- |
| `template` | Required: `ux-review`, `ci-speed` and so on |
| `name`, `objective`, `cadence` | Those of the template |
| `pages` | Labels of `projects.pages`. All own pages, if the template needs pages. All pages for `competitor-parity` |
| `redesign` | Only for `better-page`, which needs it: the address of the page |

The whole file is checked before anything is written. A loop or context item whose name the project
already has stays as it is, so the command can run again and never undoes an edit made in the app. It
never removes anything. It skips a project that garimpo doesn't have, applies the rest, and exits with
an error that names the skipped one.

[`examples/loops/public.toml`](../../examples/loops/public.toml) has the setup of garimpo, lune, elo
and serialmint. Keep the file of a private project out of this repository.

## Recorded Runs

Each template has a recorded run in `examples/loops/recordings`. They are of a fictional shop, with
problems planted in its pages, its CI history, its metrics and its logs:

| File | Holds |
| --- | --- |
| `examples/loops/site` | The pages of the shop and of its competitor |
| `examples/loops/ci.sql` | Runs, jobs, logs, crashes and mutants |
| `examples/loops/panfold.toml` | Its setup, with all 14 loops |
| `src/serve/templates_tests.rs` | Eight days of metrics and logs, the recorder and the replay |

A real Claude, a real Chrome and real metric and log stores made each recording. It has what the agent
read, what it answered and what garimpo kept. The tests replay it through the server, the runner and
the MCP tools. They check that garimpo keeps the same suggestions, and that one is about a planted
problem. A replay doesn't show that a changed prompt still works, so record again after changing one.

To record, start [VictoriaMetrics](https://victoriametrics.com/) and Loki with empty folders, and let
Loki take old lines (`reject_old_samples: false`). Then, in the dev shell:

```sh
export GARIMPO_RECORD_METRICS=http://127.0.0.1:8428 GARIMPO_RECORD_LOGS=http://127.0.0.1:3100
export GARIMPO_RECORD_NOW="$(date +%s)" GARIMPO_RECORD_SEED=1
export GARIMPO_RECORD_CLAUDE="$(command -v claude)" GARIMPO_RECORD_MODEL=sonnet
export GARIMPO_TEST_BROWSER="$(command -v google-chrome)"
export GARIMPO_TEST_AXE="$(nix build --no-link --print-out-paths .#axe-core)/axe.min.js"
GARIMPO_RECORD=ux-review,ci-speed dev test --profile sweep --run-ignored only \
  -E 'test(record_the_named_templates)'
```

Unset `GARIMPO_RECORD_SEED` after the first time, and keep `GARIMPO_RECORD_NOW`. Name four or five
templates at a time. This uses your Claude subscription.
