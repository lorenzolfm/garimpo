<script lang="ts">
  import type { Snippet } from "svelte";
  import SurfaceCard from "./SurfaceCard.svelte";

  interface Props {
    title: string;
    titleId?: string;
    eyebrow?: Snippet;
    compact?: boolean;
    children?: Snippet;
    status?: Snippet;
  }

  let {
    title,
    titleId = "page-title",
    eyebrow,
    compact = false,
    children,
    status,
  }: Props = $props();
</script>

<SurfaceCard as="section" padding={compact ? "md" : "lg"} ariaLabelledby={titleId}>
  <div class="flex flex-wrap items-center justify-between gap-6">
    <div class="min-w-0 max-w-2xl flex-[1_1_18rem] space-y-2.5 wrap-anywhere">
      {#if eyebrow}
        <div>
          {@render eyebrow()}
        </div>
      {/if}
      <h1
        id={titleId}
        class={[
          "font-semibold tracking-tight text-fg-primary",
          compact ? "text-xl sm:text-2xl" : "text-2xl sm:text-[32px] sm:leading-[1.15]",
        ]}
      >
        {title}
      </h1>
      {#if children}
        <p class={[compact ? "text-sm" : "text-[15px]", "leading-relaxed text-fg-secondary"]}>
          {@render children()}
        </p>
      {/if}
    </div>

    {#if status}
      <div class="min-w-0 max-w-full">
        {@render status()}
      </div>
    {/if}
  </div>
</SurfaceCard>
