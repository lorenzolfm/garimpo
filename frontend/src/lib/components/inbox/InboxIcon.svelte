<script lang="ts">
  import type { InboxGradeName, InboxStateName } from "$lib/inbox";

  type GroupIcon = "reliability" | "delivery" | "tests" | "performance" | "loop" | "project";
  export type InboxIconName = InboxStateName | InboxGradeName | GroupIcon | "expand";

  let { name, class: className = "h-4 w-4" }: { name: InboxIconName; class?: string } = $props();

  const PATHS: Record<InboxIconName, readonly string[]> = {
    "ready-for-review": [
      "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z",
      "M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0",
    ],
    suggested: ["M9 18h6", "M10 22h4", "M12 2a7 7 0 0 0-4 12.7V17h8v-2.3A7 7 0 0 0 12 2z"],
    "got-worse": ["M3 7l6 6 4-4 8 8", "M21 11v6h-6"],
    "not-fixed": ["M3 12a9 9 0 1 0 3-6.7L3 8", "M3 3v5h5", "M12 8v4", "M12 16h.01"],
    "check-now": ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M10 8l6 4-6 4z"],
    "cant-tell": ["M4 4l16 16", "M10 5a7 7 0 0 1 9 9", "M17 17A7 7 0 0 1 7 7"],
    verifying: ["M4 11a7 7 0 1 0 14 0 7 7 0 1 0-14 0", "M16 16l5 5", "M8 11l2 2 4-4"],
    fixed: ["M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z", "M8 12l3 3 5-6"],
    held: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M10 9v6", "M14 9v6"],
    reflect: [
      "M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0",
      "M9.1 9a3 3 0 0 1 5.8 1c0 2-2.9 2.5-2.9 4",
      "M12 17.5h.01",
    ],
    filing: ["M12 19V5", "M6 11l6-6 6 6"],
    filed: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M11 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0"],
    "in-progress": ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M12 6v6l4 2"],
    measuring: ["M3 3v18h18", "M7 15l4-5 3 3 5-7"],
    snoozed: ["M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z"],
    muted: ["M11 5 6 9H2v6h4l5 4z", "M22 9l-6 6", "M16 9l6 6"],
    closed: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M8 12l3 3 5-6"],
    stopped: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M9 9h6v6H9z"],
    resolved: ["M20 6 9 17l-5-5"],
    dismissed: ["M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0", "M15 9l-6 6", "M9 9l6 6"],
    critical: ["M12 3 2 20h20z", "M12 10v4", "M12 17h.01"],
    high: ["M6 11l6-6 6 6", "M6 18l6-6 6 6"],
    medium: ["M5 9h14", "M5 15h14"],
    low: ["M6 9l6 6 6-6"],
    reliability: ["M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z", "M8 12h2l1.5-3 2 5 1-2H16"],
    delivery: [
      "M4 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
      "M4 18a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
      "M16 8a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
      "M6 8v8",
      "M18 10c0 4-6 3-11 6.5",
    ],
    tests: [
      "M9 3h6",
      "M10 3v6L4.5 19a1.5 1.5 0 0 0 1.3 2h12.400a1.5 1.5 0 0 0 1.3-2L14 9V3",
      "M7 15h10",
    ],
    performance: ["M22 12h-4l-3 9L9 3l-3 9H2"],
    loop: [
      "M17 2l4 4-4 4",
      "M3 11V9a3 3 0 0 1 3-3h15",
      "M7 22l-4-4 4-4",
      "M21 13v2a3 3 0 0 1-3 3H3",
    ],
    project: ["M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"],
    expand: ["M6 9l6 6 6-6"],
  };
</script>

<svg
  class={["shrink-0", className]}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.75"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#each PATHS[name] as d (d)}
    <path {d} />
  {/each}
</svg>
