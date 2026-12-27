<script lang="ts">
  import type { Snippet } from "svelte";
  import { FORM_LABEL_CLASSES, type FormControlSize } from "./form-control";

  interface Props {
    id?: string | null;
    label?: string | Snippet;
    size?: FormControlSize;
    wrapperClass?: string;
    children: Snippet;
  }

  let { id, label, size = "md", wrapperClass = "", children }: Props = $props();
</script>

{#if label || wrapperClass}
  <div class={["space-y-1.5", wrapperClass]}>
    {#if label}
      <label for={id} class={FORM_LABEL_CLASSES[size]}>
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
