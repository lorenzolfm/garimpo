<script lang="ts">
  import { assertInvariant } from "$lib/invariant";
  import { isLifecycleState, lifecycleVisual, type LifecycleState } from "$lib/visual-system";
  import type { ClassValue } from "svelte/elements";

  export type StateIconName = LifecycleState;

  interface Props {
    state: StateIconName;
    colored?: boolean;
    title?: string;
    label?: string;
    class?: ClassValue;
  }

  let { state, colored = true, title, label, class: className = "h-4 w-4" }: Props = $props();

  const EYE = [
    "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z",
    "M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
  ] as const;
  const LIGHTBULB = [
    "M9 18h6",
    "M10 22h4",
    "M12 2a7 7 0 0 0-4 12.7V17h8v-2.3A7 7 0 0 0 12 2z",
  ] as const;
  const CLOCK = ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M12 6v6l4 2"] as const;
  const CHECK_CIRCLE = ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M8 12l3 3 5-6"] as const;
  const ALERT_CIRCLE = [
    "M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0",
    "M12 8v4",
    "M12 16h.01",
  ] as const;
  const PAUSE_CIRCLE = ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M10 9v6", "M14 9v6"] as const;
  const STOP_CIRCLE = ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M9 9h6v6H9z"] as const;
  const X_CIRCLE = ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M15 9l-6 6", "M9 9l6 6"] as const;

  const PATHS: Readonly<Record<StateIconName, readonly string[]>> = {
    "ready-for-review": EYE,
    suggested: LIGHTBULB,
    "got-worse": ["M3 7l6 6 4-4 8 8", "M21 11v6h-6"],
    "not-fixed": ["M3 12a9 9 0 1 0 3-6.7L3 8", "M3 3v5h5", "M12 8v4", "M12 16h.01"],
    "check-now": ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M10 8l6 4-6 4z"],
    "cant-tell": ["M4 4l16 16", "M10 5a7 7 0 0 1 9 9", "M17 17A7 7 0 0 1 7 7"],
    verifying: ["M4 11a7 7 0 1 0 14 0 7 7 0 1 0-14 0", "M16 16l5 5", "M8 11l2 2 4-4"],
    fixed: ["M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z", "M8 12l3 3 5-6"],
    held: PAUSE_CIRCLE,
    reflect: [
      "M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0",
      "M9.1 9a3 3 0 0 1 5.8 1c0 2-2.9 2.5-2.9 4",
      "M12 17.5h.01",
    ],
    filing: ["M12 19V5", "M6 11l6-6 6 6"],
    filed: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M11 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0"],
    "in-progress": CLOCK,
    measuring: ["M3 3v18h18", "M7 15l4-5 3 3 5-7"],
    snoozed: ["M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z"],
    muted: ["M11 5 6 9H2v6h4l5 4z", "M22 9l-6 6", "M16 9l6 6"],
    closed: CHECK_CIRCLE,
    stopped: STOP_CIRCLE,
    resolved: ["M20 6 9 17l-5-5"],
    dismissed: X_CIRCLE,
    done: CHECK_CIRCLE,
    failed: ALERT_CIRCLE,
    error: ALERT_CIRCLE,
    crashed: ALERT_CIRCLE,
    timed_out: ALERT_CIRCLE,
    worker_lost: ALERT_CIRCLE,
    incomplete: ALERT_CIRCLE,
    running: CLOCK,
    leased: CLOCK,
    stopping: STOP_CIRCLE,
    active: CLOCK,
    queued: PAUSE_CIRCLE,
    pending: PAUSE_CIRCLE,
    waiting: PAUSE_CIRCLE,
    succeeded: CHECK_CIRCLE,
    ok: CHECK_CIRCLE,
    online: CHECK_CIRCLE,
    cancelled: X_CIRCLE,
    preempted: X_CIRCLE,
    skipped: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M8 12h8"],
    scheduled: [
      "M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
      "M16 2v4",
      "M8 2v4",
      "M3 10h18",
    ],
    offline: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M8 12h8"],
  };

  const resolved = $derived.by(() => {
    assertInvariant(isLifecycleState(state), `unknown LifecycleState ${String(state)}`);
    assertInvariant(
      label === undefined || label.trim().length > 0,
      "StateIcon label must be non-empty when provided",
    );
    assertInvariant(
      title === undefined || title.trim().length > 0,
      "StateIcon title must be non-empty when provided",
    );
    const paths = PATHS[state];
    assertInvariant(paths.length > 0, `StateIcon paths missing for ${state}`);
    return {
      visual: lifecycleVisual(state),
      paths,
      hasAccessibleName: label !== undefined || title !== undefined,
    };
  });
</script>

<svg
  class={["shrink-0", colored && resolved.visual.textClass, className]}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="round"
  stroke-linejoin="round"
  data-state-icon={state}
  aria-hidden={resolved.hasAccessibleName ? undefined : "true"}
  role={resolved.hasAccessibleName ? "img" : undefined}
  aria-label={label}
>
  {#if title}
    <title>{title}</title>
  {/if}
  {#each resolved.paths as d (d)}
    <path {d} />
  {/each}
</svg>
