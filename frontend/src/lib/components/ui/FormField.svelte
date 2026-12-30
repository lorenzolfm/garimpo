<script lang="ts">
  import type { Snippet } from "svelte";
  import { resolveFormFieldState, type FormControlSize } from "./form-control";

  interface Props {
    for: string;
    label: string | Snippet;
    density?: FormControlSize;
    class?: string;
    children: Snippet;
  }

  let { for: htmlFor, label, density = "md", class: className = "", children }: Props = $props();

  const resolved = $derived(resolveFormFieldState(htmlFor, label, density, className));
</script>

<div class={["group", resolved.densityClass, resolved.className]}>
  <label for={htmlFor} class={resolved.labelClass}>
    {#if typeof label === "string"}
      {label}
    {:else}
      {@render label()}
    {/if}
  </label>
  {@render children()}
</div>
