<script lang="ts">
  import { sparkline, weekOf, rowKey, type InboxGroupView } from "$lib/inbox";
  import InboxIcon, { type InboxIconName } from "./InboxIcon.svelte";
  import InboxRow from "./InboxRow.svelte";

  interface Props {
    group: InboxGroupView;
    now: number;
    gradeAction: string;
    showAllHref: string | null;
    isOpen: boolean;
    ontoggle: (isOpen: boolean) => void;
  }

  let { group, now, gradeAction, showAllHref, isOpen, ontoggle }: Props = $props();

  const CHART = { width: 72, height: 18 };

  const week = $derived(weekOf(group.newByDay));
  const line = $derived(sparkline(group.newByDay, CHART.width, CHART.height));
  const icon = $derived.by((): InboxIconName => {
    switch (group.key) {
      case "reliability":
      case "delivery":
      case "tests":
      case "performance":
        return group.key;
      default:
        return group.key.startsWith("loop:") ? "loop" : "project";
    }
  });
</script>

<details
  open={isOpen}
  ontoggle={(event) => ontoggle(event.currentTarget.open)}
  data-group={group.key}
  class="group/card surface-card rounded-card border border-border-subtle"
>
  <summary
    class="flex min-h-10 cursor-pointer list-none flex-wrap items-center gap-x-3 gap-y-1.5
           rounded-card bg-surface-subtle px-3.5 py-2 hover:bg-surface-elevated
           group-open/card:rounded-b-none [&::-webkit-details-marker]:hidden"
  >
    <span class="flex min-w-0 items-center gap-2">
      <InboxIcon name={icon} class="h-4 w-4 text-fg-primary" />
      <h2 class="min-w-0 truncate text-sm font-semibold text-fg-primary">{group.name}</h2>
    </span>
    <span
      title="New items on each of the last 14 days"
      class="flex items-center gap-2 text-xs text-fg-secondary"
    >
      <svg
        viewBox={`-2 -2 ${CHART.width + 4} ${CHART.height + 4}`}
        class="h-4 w-16 shrink-0 text-fg-primary"
        aria-hidden="true"
      >
        <path d={line.path} fill="none" stroke="currentColor" stroke-width="1.5" />
        <circle cx={line.last.x} cy={line.last.y} r="2" fill="currentColor" />
      </svg>
      <span>
        <span class="font-semibold text-fg-primary">{week.thisWeek} new this week</span>,
        {week.change}
      </span>
    </span>
    <span class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-secondary sm:ml-auto">
      <span>Suggestions <b class="font-mono text-fg-primary">{group.suggested}</b></span>
      {#if group.held > 0}
        <span>Held <b class="font-mono text-fg-primary">{group.held}</b></span>
      {/if}
      <span>In progress <b class="font-mono text-fg-primary">{group.inProgress}</b></span>
      <span>Ready for review <b class="font-mono text-fg-primary">{group.readyForReview}</b></span>
    </span>
    <InboxIcon
      name="expand"
      class="h-4 w-4 text-fg-secondary transition-transform group-open/card:rotate-180"
    />
  </summary>
  <ul aria-label={group.name} class="border-t border-border-subtle">
    {#each group.rows as row (rowKey(row))}
      <InboxRow {row} {now} {gradeAction} />
    {:else}
      <li class="px-4 py-3 text-sm text-fg-secondary">Nothing from this group is here.</li>
    {/each}
  </ul>
  {#if showAllHref && group.rowsTotal > group.rows.length}
    <p class="border-t border-border-subtle px-4 py-2 text-sm">
      <a
        href={showAllHref}
        class="inline-flex min-h-11 items-center text-fg-primary underline underline-offset-2
               hover:decoration-2 sm:min-h-8"
      >
        Show all {group.rowsTotal}
        <span class="sr-only">in {group.name}</span>
      </a>
    </p>
  {/if}
</details>
