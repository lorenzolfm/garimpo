<script lang="ts">
  import {
    comebacksText,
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

  const shown = $derived(problemsIn(rows));
</script>

{#snippet moment(label: string, iso: string | null)}
  {#if iso}
    <span class="whitespace-nowrap">
      {label} <time datetime={iso} title={exactTime(iso)}>{momentText(iso, now, EXACT_ZONE)}</time>
    </span>
  {/if}
{/snippet}

<details
  data-group="stopped"
  class="group/card surface-card rounded-card border border-border-subtle"
>
  <summary
    class="flex cursor-pointer list-none flex-wrap items-center gap-x-4 gap-y-2 rounded-card px-4
           py-3 hover:bg-surface-subtle [&::-webkit-details-marker]:hidden"
  >
    <span class="flex min-w-0 items-center gap-2.5">
      <InboxIcon name="stopped" class="h-5 w-5 text-fg-secondary" />
      <h2 class="text-base font-semibold text-fg-primary">Stopped on its own</h2>
      <span class="font-mono text-sm text-fg-secondary">{total}</span>
    </span>
    <span class="text-xs text-fg-secondary sm:ml-auto">In the last day. Nothing to do.</span>
    <InboxIcon
      name="expand"
      class="h-4 w-4 text-fg-secondary transition-transform group-open/card:rotate-180"
    />
  </summary>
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
          {#if head.comebacks > 0}<span>{comebacksText(head.comebacks)}</span>{/if}
          {@render moment("started", row.startedAt)}
          {@render moment("stopped", head.stoppedAt)}
        </span>
      </li>
    {/each}
  </ul>
  {#if total > shown}
    <p class="border-t border-border-subtle px-4 py-2 text-sm text-fg-secondary">
      Only the newest {shown} are here.
      <a class="text-fg-primary underline underline-offset-2 hover:decoration-2" href={allHref}>
        See everything that stopped
      </a>
    </p>
  {/if}
</details>
