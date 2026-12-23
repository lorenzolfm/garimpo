<script lang="ts">
  import { navigating } from "$app/state";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { PageHeader, StatusBadge, SurfaceCard } from "$lib/components/ui";
  import { hasExternalOpenDialog, isEditableTarget } from "$lib/keyboard-shortcuts";
  import { INBOX_TRAYS, impactText, nextRowIndex, nextStep, suggestionBadge } from "$lib/loops";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();
  let list = $state<HTMLUListElement>();

  const isLoading = $derived(navigating.to?.route.id === "/inbox");
  const link = "text-accent underline underline-offset-2 hover:text-accent-hover";

  function moveFocus(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      isEditableTarget(event.target) ||
      hasExternalOpenDialog(document, null)
    ) {
      return;
    }
    const rows = Array.from(list?.querySelectorAll<HTMLAnchorElement>("a[data-row]") ?? []);
    const current = rows.findIndex((row) => row === document.activeElement);
    const next = nextRowIndex(event.key, current, rows.length);
    if (next !== null) {
      event.preventDefault();
      rows[next].focus();
    }
  }
</script>

<svelte:window onkeydown={moveFocus} />

<div class="space-y-6">
  <PageHeader title="Inbox">
    What the loops of every project suggest. You start every change.
    <a class={link} href="/sentinel">Sentinel findings</a> and
    <a class={link} href="/insights">CI insights</a> have their own lists.
  </PageHeader>

  <nav aria-label="Inbox trays" class="flex flex-wrap gap-2">
    {#each INBOX_TRAYS as tray (tray.id)}
      <a
        href={`/inbox?tray=${tray.id}`}
        aria-current={tray.id === data.tray ? "page" : undefined}
        class="inline-flex min-h-11 items-center gap-2 rounded-control border border-border-default
               bg-surface-subtle px-4 text-sm font-medium text-fg-secondary transition-colors
               hover:border-border-strong hover:text-fg-primary aria-[current=page]:border-accent
               aria-[current=page]:text-fg-primary"
      >
        {tray.label}
        <span class="font-mono text-xs">{data.counts[tray.id]}</span>
      </a>
    {/each}
  </nav>

  <p role="status" class={isLoading ? "text-sm text-fg-secondary" : "sr-only"}>
    {isLoading ? "Loading suggestions…" : ""}
  </p>

  {#if data.items.length > 0}
    <ul
      bind:this={list}
      aria-label="Suggestions"
      aria-busy={isLoading}
      class={["space-y-3 transition-opacity", isLoading && "opacity-60"]}
    >
      {#each data.items as item (item.suggestion.publicId)}
        {@const badge = suggestionBadge(item.suggestion.state)}
        <li>
          <a
            data-row
            href={`/suggestions/${item.suggestion.publicId}`}
            class="surface-card block space-y-2 rounded-card border border-border-subtle p-5
                   transition-colors hover:border-border-strong"
          >
            <span class="flex flex-wrap items-center gap-2 text-xs text-fg-secondary">
              <StatusBadge tone={badge.tone} label={badge.label} size="sm" live={false} />
              <span>{impactText(item.suggestion.impact)}</span>
              <span aria-hidden="true">·</span>
              <span class="font-mono">{item.projectSlug}</span>
              <span aria-hidden="true">·</span>
              <span>{item.loopName}</span>
              <span aria-hidden="true">·</span>
              <Timestamp iso={item.suggestion.stateChangedAt} />
            </span>
            <span class="block font-semibold text-fg-primary wrap-anywhere">
              {item.suggestion.title}
            </span>
            <span class="line-clamp-2 text-sm text-fg-secondary wrap-anywhere">
              {item.suggestion.problem}
            </span>
            <span class="block text-xs text-fg-secondary">{nextStep(item.suggestion.state)}</span>
          </a>
        </li>
      {/each}
    </ul>
    {#if data.hasMore}
      <p class="text-sm text-fg-secondary">
        Only the {data.items.length} most recent are here. Open a loop to see the rest of its own.
      </p>
    {/if}
    <p class="hidden text-xs text-fg-secondary sm:block">
      <kbd class="font-mono">j</kbd> and <kbd class="font-mono">k</kbd> move,
      <kbd class="font-mono">Enter</kbd> opens, <kbd class="font-mono">?</kbd> lists every shortcut.
    </p>
  {:else}
    <SurfaceCard as="section" ariaLabelledby="empty-inbox" class="space-y-2">
      <h2 id="empty-inbox" class="text-lg font-semibold">
        {#if data.tray === "needs-you"}
          Nothing needs you
        {:else if data.tray === "in-flight"}
          Nothing is in flight
        {:else}
          Nothing is done yet
        {/if}
      </h2>
      <p class="text-sm text-fg-secondary">
        {#if data.tray === "needs-you"}
          Suggestions come from loops. Open a
          <a class={link} href="/projects">project</a> and its Loops tab to add one or run it.
        {:else if data.tray === "in-flight"}
          A suggestion comes here when you start it, and leaves when its pull request is ready.
        {:else}
          Suggestions that you dismissed or reflected on end here.
        {/if}
      </p>
    </SurfaceCard>
  {/if}
</div>
