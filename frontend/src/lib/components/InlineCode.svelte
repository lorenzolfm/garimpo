<script lang="ts">
  import { textParts } from "$lib/inbox-item";

  let { text }: { text: string } = $props();
</script>

{#each textParts(text) as part}{#if part.isCode}<code
      class="rounded border border-border-subtle bg-canvas px-1 py-0.5 font-mono text-[0.85em]
             text-fg-primary">{part.text}</code
    >{:else}{part.text}{/if}{/each}
