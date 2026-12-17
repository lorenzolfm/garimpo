<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    id?: string;
    level?: "h2" | "h3";
    icon?: Snippet;
  }

  let { title, id, level = "h2", icon }: Props = $props();
</script>

<div class="flex items-center gap-2.5">
  {#if icon}
    <span aria-hidden="true" class="inline-flex shrink-0 text-fg-muted">
      {@render icon()}
    </span>
  {/if}
  <svelte:element this={level} {id} class="text-lg font-semibold tracking-tight text-fg-primary">
    {title}
  </svelte:element>
</div>
