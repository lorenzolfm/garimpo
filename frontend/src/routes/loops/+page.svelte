<script lang="ts">
  import { goto } from "$app/navigation";
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import InboxIcon from "$lib/components/inbox/InboxIcon.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StateIcon from "$lib/components/ui/StateIcon.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { itemHref, startHref, type InboxRowView } from "$lib/inbox";
  import { isEditableTarget } from "$lib/keyboard-shortcuts";
  import {
    LOOP_HEALTH_OPTIONS,
    LOOP_SORT_OPTIONS,
    filterAndSortLoops,
    healthLabel,
    isBuiltinLoopKind,
    loopCardHref,
    loopsHref,
    readStarredLoopIds,
    sparklineGeometry,
    writeStarredLoopIds,
    type LoopCardView,
    type LoopHealthName,
    type LoopSortName,
  } from "$lib/loops-home";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();

  let starredIds = $state<Set<string>>(
    typeof window !== "undefined" ? readStarredLoopIds(window.localStorage) : new Set(),
  );
  let focusedIndex = $state<number>(-1);

  const allCards = $derived(data.home?.loops ?? []);
  const projectSlugs = $derived(data.home?.projectSlugs ?? []);
  const visibleCards = $derived(filterAndSortLoops(allCards, data.query, starredIds));

  const clampedFocus = $derived(
    visibleCards.length === 0 ? -1 : Math.min(focusedIndex, visibleCards.length - 1),
  );

  function healthTone(health: LoopHealthName): "error" | "warning" | "ok" {
    switch (health) {
      case "critical":
        return "error";
      case "attention":
        return "warning";
      case "healthy":
        return "ok";
    }
  }

  function sparklineStroke(health: LoopHealthName): string {
    switch (health) {
      case "critical":
        return "stroke-status-error-text";
      case "attention":
        return "stroke-status-warning-text";
      case "healthy":
        return "stroke-status-ok-text";
    }
  }

  function toggleStar(loopId: string) {
    const next = new Set(starredIds);
    if (next.has(loopId)) {
      next.delete(loopId);
    } else {
      next.add(loopId);
    }
    starredIds = next;
    if (typeof window !== "undefined") {
      writeStarredLoopIds(window.localStorage, next);
    }
  }

  function updateQuery(change: Partial<typeof data.query>) {
    void goto(loopsHref(data.query, change));
  }

  function handleKeydown(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      isEditableTarget(event.target)
    ) {
      return;
    }
    if (visibleCards.length === 0) {
      return;
    }
    if (event.key === "j") {
      event.preventDefault();
      focusedIndex = clampedFocus < 0 ? 0 : Math.min(visibleCards.length - 1, clampedFocus + 1);
    } else if (event.key === "k") {
      event.preventDefault();
      focusedIndex = clampedFocus <= 0 ? 0 : clampedFocus - 1;
    } else if (event.key === "s" && clampedFocus >= 0) {
      event.preventDefault();
      toggleStar(visibleCards[clampedFocus].id);
    } else if (event.key === "Enter" && clampedFocus >= 0) {
      event.preventDefault();
      void goto(loopCardHref(visibleCards[clampedFocus]));
    }
  }

  function rowStartHref(row: InboxRowView): string | null {
    return row.sharesCause ? null : startHref(row.members[0]);
  }

  function cardIconName(card: LoopCardView): "reliability" | "performance" | "loop" {
    if (card.kind === "builtin-reliability") {
      return "reliability";
    }
    if (card.kind === "builtin-ci-speed") {
      return "performance";
    }
    return "loop";
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="space-y-6">
  <PageHeader title="Loops">Standing checks and agent loops across your projects.</PageHeader>

  {#if data.problem}
    <AlertBanner>{data.problem}</AlertBanner>
  {:else if data.home}
    {#if data.home.sentinelPaused}
      <AlertBanner tone="warning">
        Sentinel is paused. Reliability sweeps will not file new suggestions until resumed.
      </AlertBanner>
    {/if}

    {#if data.home.missing.length > 0}
      <AlertBanner tone="warning">
        Some sources could not be read: {data.home.missing.join(", ")}.
      </AlertBanner>
    {/if}

    <div
      class="flex flex-wrap items-center justify-between gap-3 rounded-card border
             border-border-subtle bg-surface p-3"
    >
      <div class="flex flex-wrap items-center gap-2.5">
        <div class="min-w-40">
          <SelectInput
            aria-label="Filter by project"
            value={data.query.project ?? ""}
            onchange={(event) => {
              const value = event.currentTarget.value;
              updateQuery({ project: value || null });
            }}
          >
            <option value="">All projects</option>
            {#each projectSlugs as slug (slug)}
              <option value={slug}>{slug}</option>
            {/each}
          </SelectInput>
        </div>

        <div class="min-w-36">
          <SelectInput
            aria-label="Filter by health"
            value={data.query.health ?? ""}
            onchange={(event) => {
              const value = event.currentTarget.value;
              updateQuery({ health: (value || null) as LoopHealthName | null });
            }}
          >
            <option value="">All health</option>
            {#each LOOP_HEALTH_OPTIONS as option (option.id)}
              <option value={option.id}>{option.label}</option>
            {/each}
          </SelectInput>
        </div>

        <Button
          variant={data.query.starred ? "primary" : "secondary"}
          size="sm"
          aria-pressed={data.query.starred}
          onclick={() => updateQuery({ starred: !data.query.starred })}
          class="min-h-10 gap-1.5"
        >
          <svg
            class="h-3.5 w-3.5 shrink-0"
            viewBox="0 0 24 24"
            fill={data.query.starred ? "currentColor" : "none"}
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <polygon
              points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77
                      5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"
            />
          </svg>
          <span>Starred</span>
        </Button>

        {#if data.query.project || data.query.health || data.query.starred}
          <Button
            variant="plain"
            size="sm"
            onclick={() => updateQuery({ project: null, health: null, starred: false })}
            class="text-fg-secondary hover:text-fg-primary"
          >
            Clear
          </Button>
        {/if}
      </div>

      <div class="flex items-center gap-2">
        <span class="text-xs font-medium text-fg-muted">Sort</span>
        <div class="min-w-40">
          <SelectInput
            aria-label="Sort loops"
            value={data.query.sort}
            onchange={(event) => {
              updateQuery({ sort: event.currentTarget.value as LoopSortName });
            }}
          >
            {#each LOOP_SORT_OPTIONS as option (option.id)}
              <option value={option.id}>{option.label}</option>
            {/each}
          </SelectInput>
        </div>
      </div>
    </div>

    {#if visibleCards.length === 0}
      <SurfaceCard as="section" class="py-12 text-center">
        <p class="text-sm font-medium text-fg-primary">No loops match these filters.</p>
        <p class="mt-1 text-sm text-fg-secondary">
          {#if data.query.starred}
            Star any loop card to keep it pinned here, or clear the Starred filter.
          {:else}
            Try clearing your filters or enable a project to see its built-in loops.
          {/if}
        </p>
      </SurfaceCard>
    {:else}
      <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
        {#each visibleCards as card, cardIndex (card.id)}
          {@const href = loopCardHref(card)}
          {@const starred = starredIds.has(card.id)}
          {@const spark = sparklineGeometry(card.newByDay, 84, 24)}
          {@const focused = cardIndex === clampedFocus}
          <SurfaceCard
            as="article"
            padding="none"
            class={focused
              ? "flex flex-col justify-between transition-colors ring-2 ring-fg-primary"
              : "flex flex-col justify-between transition-colors"}
          >
            <div class="flex items-start justify-between gap-3 p-4 pb-3">
              <div class="min-w-0 space-y-1">
                <div class="flex flex-wrap items-center gap-2">
                  <InboxIcon name={cardIconName(card)} class="h-4 w-4 text-fg-muted" />
                  <a
                    {href}
                    class="truncate text-base font-semibold text-fg-primary underline-offset-2
                           hover:underline"
                  >
                    {card.name}
                  </a>
                  {#if isBuiltinLoopKind(card.kind)}
                    <span
                      class="rounded-control border border-border-default bg-surface-subtle px-1.5
                             py-0.5 font-mono text-[11px] font-medium text-fg-secondary"
                    >
                      Built-in
                    </span>
                  {/if}
                  {#if card.paused}
                    <StatusBadge tone="neutral" label="Paused" size="sm" live={false} />
                  {/if}
                </div>
                <p class="font-mono text-xs text-fg-muted">{card.projectSlug}</p>
              </div>

              <div class="flex shrink-0 items-center gap-2">
                <svg
                  class="h-6 w-21 shrink-0 overflow-visible"
                  viewBox="0 0 84 24"
                  role="img"
                  aria-label={`14-day trend: ${spark.total} new items`}
                >
                  {#if spark.polyline}
                    <polyline
                      fill="none"
                      stroke-width="1.75"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      class={sparklineStroke(card.health)}
                      points={spark.polyline}
                    />
                  {/if}
                </svg>

                <StatusBadge
                  tone={healthTone(card.health)}
                  label={healthLabel(card.health)}
                  size="sm"
                  live={false}
                />

                <Button
                  variant="plain"
                  size="sm"
                  aria-label={starred
                    ? `Unstar ${card.name} on ${card.projectSlug}`
                    : `Star ${card.name} on ${card.projectSlug}`}
                  aria-pressed={starred}
                  onclick={() => toggleStar(card.id)}
                  class="h-8 w-8 p-0 text-fg-muted hover:text-fg-primary"
                >
                  <svg
                    class="h-4 w-4"
                    viewBox="0 0 24 24"
                    fill={starred ? "currentColor" : "none"}
                    stroke="currentColor"
                    stroke-width="1.75"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <polygon
                      points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77
                              5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"
                    />
                  </svg>
                </Button>
              </div>
            </div>

            <dl
              class="grid grid-cols-4 divide-x divide-border-subtle border-y border-border-subtle
                     bg-surface-subtle/50 text-center"
            >
              <div class="px-2 py-2">
                <dt class="text-[11px] text-fg-muted">Needs you</dt>
                <dd class="font-mono text-sm font-semibold tabular-nums text-fg-primary">
                  {card.counts.needsYou}
                </dd>
              </div>
              <div class="px-2 py-2">
                <dt class="text-[11px] text-fg-muted">In flight</dt>
                <dd class="font-mono text-sm font-semibold tabular-nums text-fg-secondary">
                  {card.counts.inFlight}
                </dd>
              </div>
              <div class="px-2 py-2">
                <dt class="text-[11px] text-fg-muted">Snoozed</dt>
                <dd class="font-mono text-sm font-semibold tabular-nums text-fg-muted">
                  {card.counts.snoozed}
                </dd>
              </div>
              <div class="px-2 py-2">
                <dt class="text-[11px] text-fg-muted">Done</dt>
                <dd class="font-mono text-sm font-semibold tabular-nums text-fg-muted">
                  {card.counts.done}
                </dd>
              </div>
            </dl>

            <div class="flex-1 p-4 pt-3">
              {#if card.topItems.length === 0}
                <p class="py-3 text-sm text-fg-muted">No active items — all checks clear.</p>
              {:else}
                <ul class="divide-y divide-border-subtle">
                  {#each card.topItems as row, rowIndex (`${row.members[0].kind}:${row.members[0].id}`)}
                    {@const head = row.members[0]}
                    {@const start = rowStartHref(row)}
                    {@const isPrimaryStart = rowIndex === 0 && card.health === "critical"}
                    <li class="flex items-center justify-between gap-3 py-2 first:pt-0 last:pb-0">
                      <div class="flex min-w-0 items-center gap-2">
                        <StateIcon state={head.state} class="h-4 w-4 shrink-0" />
                        <a
                          href={itemHref(head)}
                          class="truncate text-sm font-medium text-fg-primary underline-offset-2
                                 hover:underline"
                        >
                          {row.title}
                        </a>
                      </div>
                      <div class="flex shrink-0 items-center gap-2">
                        {#if row.startedAt}
                          <span class="hidden font-mono text-xs text-fg-muted sm:inline">
                            <RelativeTime iso={row.startedAt} />
                          </span>
                        {/if}
                        {#if start}
                          <Button
                            variant={isPrimaryStart ? "primary" : "secondary"}
                            size="sm"
                            href={start}
                          >
                            Start
                          </Button>
                        {:else}
                          <Button variant="secondary" size="sm" href={itemHref(head)}>Open</Button>
                        {/if}
                      </div>
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>
          </SurfaceCard>
        {/each}
      </div>
    {/if}
  {/if}
</div>
