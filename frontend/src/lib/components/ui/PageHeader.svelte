<script lang="ts">
  import type { Snippet } from "svelte";
  import SurfaceCard from "./SurfaceCard.svelte";

  interface Props {
    title: string;
    titleId?: string;
    children?: Snippet;
    status?: Snippet;
  }

  let { title, titleId = "page-title", children, status }: Props = $props();
</script>

<SurfaceCard as="section" padding="lg" ariaLabelledby={titleId}>
  <div class="flex flex-col gap-6 sm:flex-row sm:items-center sm:justify-between">
    <div class="max-w-2xl space-y-2.5">
      <h1
        id={titleId}
        class="text-2xl font-semibold tracking-tight text-fg-primary sm:text-[32px]
               sm:leading-[1.15]"
      >
        {title}
      </h1>
      {#if children}
        <p class="text-[15px] leading-relaxed text-fg-secondary">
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
