<script lang="ts">
  import type { Snippet } from "svelte";
  import { resolveFormLabelClass, type FormControlSize } from "./form-control";

  interface Props {
    for: string;
    label: string | Snippet;
    density?: FormControlSize;
    labelStyle?: "uppercase" | "compact";
    class?: string;
    children: Snippet;
  }

  let {
    for: htmlFor,
    label,
    density = "md",
    labelStyle = "uppercase",
    class: className = "",
    children,
  }: Props = $props();

  const densityClasses = {
    md: "space-y-1.5",
    sm: "space-y-1",
  } as const satisfies Record<FormControlSize, string>;

  const labelClass = $derived(resolveFormLabelClass(labelStyle === "compact" ? "sm" : density));
</script>

<div class={["group", densityClasses[density], className]}>
  <label for={htmlFor} class={labelClass}>
    {#if typeof label === "string"}
      {label}
    {:else}
      {@render label()}
    {/if}
  </label>
  {@render children()}
</div>
