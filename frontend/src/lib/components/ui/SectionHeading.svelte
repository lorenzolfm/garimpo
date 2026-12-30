<script lang="ts">
  import { assertInvariant, assertNever } from "$lib/invariant";
  import { HEADING_CLASSES } from "$lib/visual-system";
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    id?: string;
    level?: "h2" | "h3";
    icon?: Snippet;
  }

  let { title, id, level = "h2", icon }: Props = $props();

  const resolved = $derived.by(() => {
    assertInvariant(title.trim().length > 0, "SectionHeading title must be non-empty");
    if (id !== undefined) {
      assertInvariant(id.trim().length > 0, "SectionHeading id must be non-empty when provided");
    }
    switch (level) {
      case "h2":
      case "h3":
        return { title, id, level };
      default:
        return assertNever(level, "SectionHeading level");
    }
  });
</script>

<div class="flex items-center gap-2.5">
  {#if icon}
    <span aria-hidden="true" class="inline-flex shrink-0 text-fg-muted">
      {@render icon()}
    </span>
  {/if}
  <svelte:element this={resolved.level} id={resolved.id} class={HEADING_CLASSES.sectionTitle}>
    {resolved.title}
  </svelte:element>
</div>
