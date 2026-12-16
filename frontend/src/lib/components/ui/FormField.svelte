<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    for: string;
    label: string | Snippet;
    density?: "md" | "sm";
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
  } as const;

  const labelBaseClass =
    "block text-xs text-fg-secondary transition-colors group-focus-within:text-fg-primary";

  const labelStyleClasses = {
    uppercase: "font-medium uppercase tracking-wider",
    compact: "",
  } as const;
</script>

<div class={["group", densityClasses[density], className]}>
  <label for={htmlFor} class={[labelBaseClass, labelStyleClasses[labelStyle]]}>
    {#if typeof label === "string"}
      {label}
    {:else}
      {@render label()}
    {/if}
  </label>
  {@render children()}
</div>
