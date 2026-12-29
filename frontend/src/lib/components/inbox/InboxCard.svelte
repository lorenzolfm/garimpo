<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import { sparkline, weekOf, rowKey, type InboxGroupView } from "$lib/inbox";
  import InboxIcon, { type InboxIconName } from "./InboxIcon.svelte";
  import InboxRow from "./InboxRow.svelte";

  type DisclosureProps =
    | { isOpen: boolean; ontoggle: (isOpen: boolean) => void }
    | { isOpen?: undefined; ontoggle?: undefined };

  type Props = DisclosureProps & {
    group: InboxGroupView;
    now: number;
    gradeAction: string;
    showAllHref: string | null;
  };

  let { group, now, gradeAction, showAllHref, isOpen, ontoggle }: Props = $props();

  const uid = $props.id();
  const panelId = `${uid}-panel`;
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

{#snippet headerContent()}
  <span class="flex min-w-0 items-center gap-2">
    <InboxIcon name={icon} class="h-4 w-4 text-fg-primary" />
    <span class="min-w-0 truncate text-sm font-semibold text-fg-primary">{group.name}</span>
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
{/snippet}

{#snippet panelBody()}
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
{/snippet}

<section data-group={group.key} class="surface-card rounded-card border border-border-subtle">
  {#if ontoggle !== undefined && isOpen !== undefined}
    <h2>
      <Button
        variant="plain"
        fullWidth
        aria-expanded={isOpen}
        aria-controls={panelId}
        onclick={() => ontoggle(!isOpen)}
        class={[
          "flex min-h-10 cursor-pointer flex-wrap items-center gap-x-3 gap-y-1.5 rounded-card",
          "bg-surface-subtle px-3.5 py-2 text-left hover:bg-surface-elevated",
          isOpen && "rounded-b-none",
        ]}
      >
        {@render headerContent()}
        <InboxIcon
          name="expand"
          class={isOpen
            ? "h-4 w-4 rotate-180 text-fg-secondary transition-transform"
            : "h-4 w-4 text-fg-secondary transition-transform"}
        />
      </Button>
    </h2>
    <div id={panelId} hidden={!isOpen}>
      {@render panelBody()}
    </div>
  {:else}
    <h2
      class="flex min-h-10 flex-wrap items-center gap-x-3 gap-y-1.5 rounded-t-card
             bg-surface-subtle px-3.5 py-2 text-left"
    >
      {@render headerContent()}
    </h2>
    <div>
      {@render panelBody()}
    </div>
  {/if}
</section>
