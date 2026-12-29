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
    {#if resolved.label !== null}
      <label for={id} class={resolved.label.className}>
        {#if typeof resolved.label.content === "string"}
          {resolved.label.content}
        {:else}
          {@render resolved.label.content()}
        {/if}
      </label>
    {/if}
    {@render children()}
  </div>
{:else}
  {@render children()}
{/if}
