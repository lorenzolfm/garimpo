<script lang="ts">
  import type { Snippet } from "svelte";
  import SurfaceCard from "./SurfaceCard.svelte";

  interface Props {
    title: string;
    titleId?: string;
    compact?: boolean;
    children?: Snippet;
    status?: Snippet;
  }

  let { title, titleId = "page-title", compact = false, children, status }: Props = $props();
</script>

<SurfaceCard as="section" padding={compact ? "md" : "lg"} ariaLabelledby={titleId}>
  <div class="flex flex-col gap-6 sm:flex-row sm:items-center sm:justify-between">
    <div class="max-w-2xl space-y-2.5">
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
      <div class="shrink-0 self-start sm:self-center">
        {@render status()}
      </div>
    {/if}
  </div>
</SurfaceCard>
