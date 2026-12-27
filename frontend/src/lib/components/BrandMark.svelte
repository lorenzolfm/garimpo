<script lang="ts">
  import type { ClassValue } from "svelte/elements";

  let { class: className = "" }: { class?: ClassValue } = $props();
</script>

<!-- The drawing of static/favicon.svg, with an outline in the text color for a dark header. -->
<svg
  viewBox="0 0 48 48"
  class={["shrink-0 fill-accent stroke-current", className]}
  stroke-width="2.8"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d="M3 32 16 17l10 6 8 14-19 6Z" />
  <path class="fill-accent-light" d="m3 32 12-3 11-6-10-6Z" />
  <path fill="none" d="M15 29v14" />
  <path class="fill-current" d="M7 39 35 5l5 4-28 34-5-1Z" />
  <path d="M13 3c17-2 32 9 32 29L33 17l-6-5Z" />
</svg>
