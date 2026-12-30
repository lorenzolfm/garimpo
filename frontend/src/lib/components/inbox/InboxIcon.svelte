<script lang="ts">
  import StateIcon from "$lib/components/ui/StateIcon.svelte";
  import type { InboxGradeName, InboxStateName } from "$lib/inbox";
  import { assertInvariant } from "$lib/invariant";
  import { isLifecycleState } from "$lib/visual-system";

  type GroupIcon = "reliability" | "delivery" | "tests" | "performance" | "loop" | "project";
  type NonStateIcon = InboxGradeName | GroupIcon | "expand";
  export type InboxIconName = InboxStateName | NonStateIcon;

  let {
    name,
    colored = false,
    class: className = "h-4 w-4",
  }: { name: InboxIconName; colored?: boolean; class?: string } = $props();

  const PATHS: Record<NonStateIcon, readonly string[]> = {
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
  const nonStatePaths = $derived.by(() => {
    if (isLifecycleState(name)) {
      return null;
    }
    assertInvariant(Object.hasOwn(PATHS, name), `unknown InboxIconName ${String(name)}`);
    return PATHS[name];
  });
</script>

{#if isLifecycleState(name)}
  <StateIcon state={name} {colored} class={className} />
{:else}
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
    {#each nonStatePaths ?? [] as d (d)}
      <path {d} />
    {/each}
  </svg>
{/if}
