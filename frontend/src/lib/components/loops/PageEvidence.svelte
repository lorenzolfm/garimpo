<script lang="ts">
  import RelativeTime from "$lib/components/RelativeTime.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import {
    measureText,
    redesignHref,
    type SuggestionPageView,
    type SuggestionView,
  } from "$lib/loops";

  interface Props {
    page: SuggestionPageView;
    suggestion: SuggestionView;
    projectSlug: string;
  }

  let { page, suggestion, projectSlug }: Props = $props();

  const screenHref = $derived(
    `/suggestions/${suggestion.publicId}/screens/${page.screen.publicId}`,
  );
  const canRedesign = $derived(!page.isCompetitor && page.url.startsWith("https://"));
  const link = "text-fg-primary underline underline-offset-2 hover:decoration-2";
</script>

<li
  class="grid gap-4 rounded-control border border-border-subtle p-4
         sm:grid-cols-[minmax(0,14rem)_minmax(0,1fr)]"
>
  <a
    href={screenHref}
    target="_blank"
    rel="noopener"
    aria-label={`Open the ${page.screen.viewport} screenshot of ${page.label}`}
    class="block max-h-64 overflow-hidden rounded-control border border-border-control bg-canvas"
  >
    <img
      src={screenHref}
      alt=""
      width={page.screen.width}
      height={page.screen.height}
      loading="lazy"
      class="block h-auto w-full"
    />
  </a>
  <div class="min-w-0 space-y-3">
    <p class="flex flex-wrap items-center gap-2">
      <a class={[link, "font-medium wrap-anywhere"]} href={page.url} rel="noreferrer">
        {page.label}
      </a>
      {#if page.isCompetitor}
        <StatusBadge tone="neutral" label="Competitor" size="sm" live={false} />
      {/if}
    </p>
    <p class="wrap-anywhere">{page.note}</p>
    {#if page.item}
      <div class="space-y-1 rounded-control bg-canvas p-3 text-xs">
        <p class="font-mono wrap-anywhere">{page.item.element}</p>
        <p class="text-fg-secondary wrap-anywhere">
          {#if page.item.area !== "element"}{page.item.area}:{/if}
          {page.item.detail}
        </p>
      </div>
    {/if}
    {#if page.measure}
      <p class="font-mono text-sm">{measureText(page.measure)}</p>
    {/if}
    <p class="flex flex-wrap gap-x-3 gap-y-1 text-xs text-fg-secondary">
      <span>{page.screen.viewport}, {page.screen.width} pixels wide</span>
      <RelativeTime iso={page.capturedAt} />
      {#if canRedesign}
        <a class={link} href={redesignHref(projectSlug, page.url, suggestion)}>
          Draw redesigns of this page
        </a>
      {/if}
    </p>
  </div>
</li>
