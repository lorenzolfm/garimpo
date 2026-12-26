# Design Canvas

A [loop](009-loops.md) with a page to redesign suggests **designs**. The runner takes a screenshot of
the live page, the agent draws two or three variants of it in HTML and CSS, and a person compares them
on a canvas, comments, asks for revisions and picks one. The picked one goes into the issue that Start
files. Nothing is filed until then.

This document specifies the first slice
([#596](https://github.com/lorenzolfm/garimpo/issues/596)).

## The Flow

```text
 Capture ──▶ Variants ──▶ Check ──▶ Compare ──▶ Pick ──▶ Start
 the runner  the agent    the       a person    needs    files the
 opens the   draws 2      runner    comments    passed   issue
 page        or 3         audits      │  ▲      checks
                          each        ▼  │
                                   Revision
```

1. A person makes a loop with a page address. The **Better page** template on the project's Loops page
   has the settings filled in. **Draw redesigns of this page**, on a suggestion of
   [another template](011-loop-templates.md), also fills in the page and the problem.
2. A run opens the page at two sizes, reads its design system, and gives the agent the screenshots.
3. The agent answers with variants. The runner draws each one in the same browser and audits it.
4. garimpo checks the answer and stores a suggestion with a canvas.

## Model

A design suggestion is a suggestion with a canvas. Each variant is one of its options, so the inbox,
the lifecycle, Start, Dismiss and Reflect work as they do for any other.

```text
 suggestion
  ├─ design page       address, design system, when it was captured
  │   ├─ screens       desktop and mobile
  │   └─ comments
  └─ option            2 or 3
      └─ versions      up to 8: HTML, CSS, rationale, what it improves, findings
          ├─ screens   desktop and mobile
          └─ comments
```

- A **version** never changes. A revision makes the next one, and names the one that it revises.
- A **comment** is on one screen of the page or of a version. It covers the whole screen or a
  **region**, kept in thousandths of the screen, so it doesn't depend on the zoom.
- A **screen** is a WebP image of at most 384 KiB. Pages over 3,000 pixels tall are cut there.

Postgres enforces that a design suggestion is started only with a version of the chosen option that
passed its accessibility checks.

## Runs

A run with a page uses the same agent, token and budgets as any run of a loop. Only a runner with a
browser can lease it: see [the analyst guide](../analyst.md#pages-need-a-browser). A runner without
one takes other work, and the design waits.

| Step | Who |
| --- | --- |
| Open the page at 1280 × 800 and 390 × 844, and take full-height screenshots | The runner |
| Read the design system from the computed styles | The runner |
| Draw the variants, seeing the screenshots and that system | The agent |
| Draw each variant at both sizes and audit it | The runner |
| Check the answer, and store it | garimpo |

A page that doesn't open, or answers 400 or more, fails the attempt with "the browser couldn't open or
draw the page". A run that finds nothing worth changing says so and suggests nothing.

The page is opened without signing in. Pages behind a login need a later slice.

### Design System

garimpo reads the colors, fonts, type sizes, spacing, corners and components that the page uses, with
how often, and lists **inconsistencies**, such as two colors that are almost the same.

- They go in the prompt, and the agent is told to stay within them.
- They are stored as one context item of the project per page, of the kind *Design system*. Each run
  updates it, and every later loop reads it. A project that already has 20 context items gets no
  new one.
- The suggestion page shows them. The agent is told to count an inconsistency that people would
  notice as a problem to solve.

### Accessibility Checks

Every version is checked at both sizes, by the runner and not by the agent:

| Check | Fails when |
| --- | --- |
| Contrast | Text has less than 4.5:1, or 3:1 when it is large |
| Labels | A control has no name or only a placeholder, or an image has no text alternative |
| Focus order | The keyboard's order differs from what is seen, or a `tabindex` is over 0 |

A version that fails can't be picked. What failed goes into the next revision. Text over a picture is
reported for a person to look at, because its contrast can't be measured, and doesn't block. The check
looks at the backgrounds of an element's ancestors, so it misses text that is moved over something
else.

Passing these checks isn't proof that a page is accessible. They are the ones that a machine can do.

### Revisions

**Ask for a revision** queues an analysis of the kind `revise`. The agent gets the version, its
screenshots, its findings, the comments on it and the comments on the page as it is now. It answers
with a whole new version of the same option. One revision of a suggestion runs at a time, and the
page refreshes until it ends.

A revision counts in the loop's weekly budget and in the daily budget of all projects. It doesn't
count in the project's 5 a day, or a person would run out in the middle of a design. Starting or
dismissing the suggestion cancels an open one.

## Safety

The HTML comes from an agent that has seen a page which others may write to, so it is untrusted:

- garimpo refuses a variant with a script, an event handler, a `javascript:` address, a frame, or a
  `<link>`, `<meta>` or `<base>` tag.
- The canvas shows it in an `<iframe sandbox="">` with a policy that loads nothing from the network.
  Scripts can't run even if a check missed one, and the frame has its own origin.
- The runner draws it under the same policy, with scripts off, in a browser that can't reach any
  address. A redirect in the page would otherwise carry data out before garimpo refuses it.
- The runner opens the live page in a browser that reaches only
  [public `https://` addresses](../analyst.md#pages-need-a-browser), so the page can't use the
  runner to read a private network.
- Screens are served as `image/webp` with `nosniff`, to signed-in users only.
- In the issue, the HTML and CSS are in fenced blocks, and a `@name` in the agent's words or in what
  was found on the page notifies nobody.

The screenshots go to Anthropic with the prompt, as the form says.

## Canvas

It is on the suggestion's page, above the options. The page as it is now comes first, then one column
per option, with its versions below each other.

| To | Do |
| --- | --- |
| Pan | Drag the background. Scrolling moves the page |
| Zoom | Ctrl or ⌘ and scroll, two fingers, the buttons, or `+`, `-` and `0` on a frame's title |
| Show a frame | Its button above the canvas. Focusing an option below also shows its version |
| Arrange | Drag a frame, or use the arrow keys on its title. Shift moves further |
| Comment | Choose **Comment** and drag over a part of a screen. The form beside the canvas comments on a whole screen |
| Compare | Choose another frame in **Compare with**. The two are put side by side |
| Pick | **Pick this version**, beside the canvas. Each option keeps the version picked for it |

The arrangement is kept in the browser, for each suggestion, because it is one person's view.
**Tidy up** forgets it.

## Start

The issue has everything that a suggestion's issue has, and:

- the page, as evidence, with links to its screenshots
- the version: rationale, what it improves, what the checks found, links to its screenshots
- the comments on it
- its HTML and CSS, unless they make the issue longer than GitHub takes

The screenshots stay in garimpo and are linked, so they need a session. `lune start --ship <issue>`
starts from this issue like from any other.

## Later Slices

- Pages behind a login, and the screens of an app that has no address
- Components of the project's own repository, instead of what the page shows of them
- Screenshots inside the issue
- Attachments and image generation, and changing a frame by hand on the canvas
