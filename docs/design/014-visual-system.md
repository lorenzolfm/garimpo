# 014: Console Visual System

This specification defines the shared visual system for the garimpo console, built directly on the
landing-page palette landed in `#780` (`frontend/src/app.css`). Its goal is to give the console the
scan speed and structural clarity of a focused product while preserving the warm paper-and-ink
character of `site/home.css`.

## 1. Color Tokens and Semantic Rules

All console colors derive from the `#780` palette in `frontend/src/app.css` via `light-dark(...)`
semantic tokens. Components must never hardcode Tailwind palette classes or raw hex/rgb literals.

### Base Palette (`frontend/src/app.css`)

| Role | Token | Value | Notes |
| --- | --- | --- | --- |
| Ink | `--ink` | `#17120e` | Primary text in light mode; canvas in dark mode |
| Cream | `--cream` | `#fff2d2` | Canvas in light mode; primary text in dark mode |
| Brand yellow | `--yellow` | `#f7c93d` | Reserved exclusively for primary actions and `BrandMark` |
| Aqua | `--aqua` / `--aqua-deep` | `#86cdc4` / `#0e9294` | In-progress / informational state |
| Green | `--green` / `--green-deep` | `#a5cc63` / `#2d6101` | Ready for review / healthy |
| Orange | `--orange` / `--orange-deep` | `#f48815` / `#d66919` | Suggested / warning / held state |
| Red | `--red` / `--red-deep` | `#f13a32` / `#ba0d01` | Failed / regression / critical state |
| Pink | `--pink` / `--pink-deep` | `#f59cab` / `#d35182` | Category marker |

### Single Action Color Rule

- `--color-accent` (brand yellow) is used **only** for:
  1. Primary action controls via `Button.svelte` (`variant="primary"`, e.g. `Check now`, `Start`).
  2. `BrandMark.svelte` (and the fallback error page button in `+error.svelte`).
- Navigation links, active tabs, sparklines, focus rings, and secondary controls use neutral ink
  and cream mixes (`--color-fg-primary`, `--color-fg-secondary`, `--color-fg-muted`,
  `--color-border-control`).
- This rule is enforced automatically by `frontend/tests/theme.test.js` and
  `frontend/tests/design-system-guard.test.js`.

### Lifecycle State Semantic Mapping

Every lifecycle state maps to one semantic color family and one icon from `StateIcon.svelte`:

- **Suggested** (`warning`, `--color-status-warning-*`, lightbulb/pause/question): `suggested`,
  `held`, `reflect`, `cant-tell`, `queued`, `pending`, `waiting`.
- **In progress** (`info`, `--color-status-info-*`, clock/stop/trend): `in-progress`, `filing`,
  `filed`, `measuring`, `verifying`, `running`, `leased`, `stopping`, `active`.
- **Ready for review** (`ok`, `--color-status-ok-*`, eye/shield-check): `ready-for-review`,
  `fixed`, `succeeded`, `ok`, `online`.
- **Done / neutral** (`neutral`, `--color-status-neutral-*`, check/moon/mute/stop): `done`,
  `closed`, `resolved`, `dismissed`, `snoozed`, `muted`, `stopped`, `cancelled`, `preempted`,
  `skipped`, `scheduled`, `offline`.
- **Failed / urgent** (`error`, `--color-status-error-*`, alert/trend-down/play): `failed`,
  `got-worse`, `not-fixed`, `check-now`, `crashed`, `timed_out`, `worker_lost`, `incomplete`,
  `error`.

## 2. Shared Visual Primitives

Typed constants and helpers live in `frontend/src/lib/visual-system.ts`. Shared Svelte components
live in `frontend/src/lib/components/ui/` and are imported directly from their component modules
(for example, `$lib/components/ui/Button.svelte`) rather than through a barrel file.

### `StateIcon.svelte`

- Renders one consistent 16px (`h-4 w-4`) SVG stroke icon per lifecycle state.
- Reused across `InboxRow.svelte`, `InboxIcon.svelte` (which delegates all lifecycle states to
  `StateIcon`), Inbox state filters, `MorningBriefingCards.svelte`, and `StatusBadge.svelte`.
- Applies the state's semantic text token by default (`colored = true`) or inherits `currentColor`
  when embedded inside a tinted badge (`colored = false`).

### `PageHeader.svelte`

- Replaces tall `SurfaceCard` title cards across all console routes with a compact single-line
  header bar separated from content by a subtle bottom rule (`border-b border-border-subtle`).
- Supports `title`, optional `eyebrow`, optional concise `children` description, and inline
  `search`, `filters`, `actions`, and `status` snippets on the same horizontal row on desktop.
- Preserves accessible heading hierarchy (`<h1 id={titleId}>`) and wraps cleanly on narrow mobile
  screens.

### `Skeleton.svelte`

- Displays page-shaped warm-paper placeholders (`line`, `row`, `card`, `inbox`, `briefing`) only
  after loading exceeds `SKELETON_DELAY_MS` (`200ms`).
- Fast loads under 200ms stay free of skeleton flicker.
- Respects `prefers-reduced-motion` via `motion-safe:animate-pulse` and exposes accessible status
  text via `sr-only`.

## 3. Density, Typography, and Landing-Page Character

- **Warm paper surfaces**: `--color-canvas` (cream in light, ink in dark) contrasts gently with
  `--color-surface` cards and `--color-surface-subtle` hover/header tints.
- **Restrained heading hierarchy**: Page titles use tight tracking (`tracking-tight`), semibold
  weight (`text-[22px] leading-7`), and clear contrast without oversized hero cards.
- **Dense list rows**: Collapsed desktop rows in `InboxRow.svelte` measure `40px` at default text
  size (`sm:min-h-10`), displaying state icon, single-line truncated title, at most two compact
  chips, relative time, hover/focus-ready primary `Start` action, and expand chevron. Secondary
  `Fix` and note blocks live inside the expandable details panel.
- **Touch targets and keyboard access**: Narrow mobile viewports preserve `44px` (`min-h-11`) touch
  targets. Keyboard shortcuts (`j`, `k`, `Enter`, `/`, `?`) and high-contrast focus rings remain
  intact.

## 4. Visual Regression Verification

Main console views (starting with Home `/` and Inbox `/inbox`) are verified with Playwright at
`1,280px` and `1,440px` desktop widths to confirm:

1. The first Inbox row renders above the fold on a `1,280x771` viewport without scrolling past a
   title card.
2. Collapsed desktop Inbox rows measure `<= 40px`.
3. Home cards align cleanly without horizontal overflow or truncated short titles.
4. Slow loads show shaped skeletons only after `200ms`.
