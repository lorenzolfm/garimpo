<script lang="ts">
  import type { Snippet } from "svelte";
  import { resolveFormControlWrapperState, type FormControlSize } from "./form-control";

  interface Props {
    id: string;
    label?: string | Snippet;
    size?: FormControlSize;
    wrapperClass?: string;
    children: Snippet;
  }

  let { id, label, size = "md", wrapperClass = "", children }: Props = $props();

  const resolved = $derived(resolveFormControlWrapperState(id, label, size, wrapperClass));
</script>

{#if resolved.hasWrapper}
  <div class={["group space-y-1.5", resolved.wrapperClass]}>
    {#if label !== undefined}
      <label for={id} class={resolved.labelClass}>
        {#if typeof label === "string"}
          {label}
        {:else}
          {@render label()}
        {/if}
      </label>
    {/if}
    {@render children()}
  </div>
{:else}
  {@render children()}
{/if}
