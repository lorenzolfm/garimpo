<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    as?: "article" | "section" | "div" | "aside";
    id?: string;
    padding?: "none" | "sm" | "md" | "lg";
    ariaLabelledby?: string;
    tabindex?: number;
    class?: string;
    children: Snippet;
  }

  let {
    as = "article",
    id,
    padding = "md",
    ariaLabelledby,
    tabindex,
    class: className = "",
    children,
  }: Props = $props();

  const paddingClasses = {
    none: "",
    sm: "px-5 py-4 sm:px-6 sm:py-5",
    md: "p-6 sm:p-7",
    lg: "px-7 py-8 sm:px-9 sm:py-9",
  } as const;
</script>

<svelte:element
  this={as}
  {id}
  {tabindex}
  aria-labelledby={ariaLabelledby}
  class={[
    "surface-card rounded-card border border-border-subtle",
    paddingClasses[padding],
    className,
  ]}
>
  {@render children()}
</svelte:element>
