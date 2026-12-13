<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    as?: "article" | "section" | "div";
    padding?: "md" | "lg";
    ariaLabelledby?: string;
    class?: string;
    children: Snippet;
  }

  let {
    as = "article",
    padding = "md",
    ariaLabelledby,
    class: className = "",
    children,
  }: Props = $props();

  const paddingClasses = {
    md: "p-6 sm:p-7",
    lg: "px-7 py-8 sm:px-9 sm:py-9",
  } as const;
</script>

<svelte:element
  this={as}
  aria-labelledby={ariaLabelledby}
  class={[
    "surface-elevated rounded-card border border-border-subtle",
    paddingClasses[padding],
    className,
  ]}
>
  {@render children()}
</svelte:element>
