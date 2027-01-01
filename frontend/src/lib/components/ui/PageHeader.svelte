<script lang="ts">
  import { assertInvariant } from "$lib/invariant";
  import { HEADING_CLASSES } from "$lib/visual-system";
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    titleId?: string;
    eyebrow?: Snippet;
    compact?: boolean;
    children?: Snippet;
    search?: Snippet;
    filters?: Snippet;
    actions?: Snippet;
    status?: Snippet;
  }

  let {
    title,
    titleId = "page-title",
    eyebrow,
    compact = false,
    children,
    search,
    filters,
    actions,
    status,
  }: Props = $props();

  const heading = $derived.by(() => {
    assertInvariant(title.trim().length > 0, "PageHeader title must be non-empty");
    assertInvariant(titleId.trim().length > 0, "PageHeader titleId must be non-empty");
    return { title, titleId };
  });
  const hasControls = $derived(Boolean(search || filters || actions || status));
</script>

<section
  aria-labelledby={heading.titleId}
  class={["border-b border-border-subtle", compact ? "pb-2.5" : "pb-3"]}
>
  {#if eyebrow}
    <div class="mb-1">
      {@render eyebrow()}
    </div>
  {/if}
  <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2.5">
    <div class="flex min-w-0 flex-wrap items-baseline gap-x-3 gap-y-1 wrap-anywhere">
      <h1 id={heading.titleId} class={[HEADING_CLASSES.pageTitle, "max-w-full"]}>
        {heading.title}
      </h1>
      {#if children}
        <p class="max-w-2xl text-sm leading-snug text-fg-secondary">
          {@render children()}
        </p>
      {/if}
    </div>

    {#if hasControls}
      <div class="flex min-w-0 flex-1 flex-wrap items-center justify-start sm:justify-end gap-2">
        {#if search}
          <div class="min-w-[12rem] flex-1 sm:max-w-xs">
            {@render search()}
          </div>
        {/if}
        {#if filters}
          <div class="flex flex-wrap items-center gap-2">
            {@render filters()}
          </div>
        {/if}
        {#if actions}
          <div class="flex max-w-full flex-wrap items-center gap-2">
            {@render actions()}
          </div>
        {/if}
        {#if status}
          <div class="min-w-0 max-w-full">
            {@render status()}
          </div>
        {/if}
      </div>
    {/if}
  </div>
</section>
