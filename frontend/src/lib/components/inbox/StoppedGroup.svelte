<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import {
    itemHref,
    momentText,
    placeText,
    problemsIn,
    rowKey,
    type InboxRowView,
  } from "$lib/inbox";
  import { EXACT_ZONE, exactTime } from "$lib/format";
  import InboxIcon from "./InboxIcon.svelte";

  interface Props {
    rows: InboxRowView[];
    total: number;
    now: number;
    allHref: string;
  }

  let { rows, total, now, allHref }: Props = $props();

  const uid = $props.id();
  const panelId = `${uid}-panel`;
  let isOpen = $state(false);

  const shown = $derived(problemsIn(rows));
</script>

{#snippet moment(label: string, iso: string | null)}
  {#if iso}
    <span class="whitespace-nowrap">
      {label} <time datetime={iso} title={exactTime(iso)}>{momentText(iso, now, EXACT_ZONE)}</time>
    </span>
  {/if}
{/snippet}

<section data-group="stopped" class="surface-card rounded-card border border-border-subtle">
  <h2>
    <Button
      variant="plain"
      fullWidth
      aria-expanded={isOpen}
      aria-controls={panelId}
      onclick={() => (isOpen = !isOpen)}
      class={[
        "flex min-h-11 cursor-pointer flex-wrap items-center gap-x-4 gap-y-2 rounded-card px-4",
        "py-3 text-left hover:bg-surface-subtle sm:min-h-10",
        isOpen && "rounded-b-none",
      ]}
    >
      <span class="flex min-w-0 items-center gap-2.5">
        <InboxIcon name="stopped" class="h-5 w-5 text-fg-secondary" />
        <span class="text-base font-semibold text-fg-primary">Stopped on its own</span>
        <span class="font-mono text-sm text-fg-secondary tabular-nums">{total}</span>
      </span>
      <span class="text-xs text-fg-secondary sm:ml-auto">In the last day. Nothing to do.</span>
      <InboxIcon
        name="expand"
        class={isOpen
          ? "h-4 w-4 rotate-180 text-fg-secondary transition-transform"
          : "h-4 w-4 text-fg-secondary transition-transform"}
      />
    </Button>
  </h2>
  <div id={panelId} hidden={!isOpen}>
    <ul aria-label="Stopped on its own" class="border-t border-border-subtle">
      {#each rows as row (rowKey(row))}
        {@const head = row.members[0]}
        <li
          class="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-border-subtle px-4 py-2
                 first:border-t-0 hover:bg-surface-subtle"
        >
          <a
            data-row
            href={itemHref(head)}
            class="min-w-0 flex-1 basis-60 py-2 text-sm font-medium wrap-anywhere text-fg-primary
                   underline-offset-2 hover:underline sm:py-0"
          >
            {row.title}
          </a>
          <span class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-fg-secondary">
            <span class="font-mono wrap-anywhere empty:hidden">{placeText(row)}</span>
            {@render moment("started", row.startedAt)}
            {@render moment("stopped", head.stoppedAt)}
          </span>
        </li>
      {/each}
    </ul>
    {#if total > shown}
      <p class="border-t border-border-subtle px-4 py-2 text-sm text-fg-secondary">
        Only the newest {shown} are here.
        <a
          class="inline-flex min-h-11 items-center text-fg-primary underline underline-offset-2
                 hover:decoration-2 sm:min-h-8"
          href={allHref}
        >
          See everything that stopped
        </a>
      </p>
    {/if}
  </div>
</section>
