<script lang="ts">
  import type { Snippet } from "svelte";
  import { assertInvariant } from "$lib/invariant";

  interface Props {
    title: string;
    summary?: string;
    open?: boolean;
    id?: string;
    class?: string;
    children: Snippet;
  }

  let {
    title,
    summary,
    open = $bindable(false),
    id,
    class: className = "",
    children,
  }: Props = $props();

  const resolved = $derived.by(() => {
    assertInvariant(
      typeof title === "string" && title.trim().length > 0,
      "DisclosureCard title must be non-empty",
    );
    assertInvariant(
      summary === undefined || (typeof summary === "string" && summary.trim().length > 0),
      "DisclosureCard summary must be non-empty when provided",
    );
    assertInvariant(typeof open === "boolean", "DisclosureCard open must be a boolean");
    assertInvariant(
      id === undefined || (typeof id === "string" && id.length > 0 && !/\s/.test(id)),
      "DisclosureCard id must be non-empty without whitespace",
    );
    assertInvariant(typeof className === "string", "DisclosureCard class must be a string");
    return {
      title: title.trim(),
      summary: summary === undefined ? null : summary.trim(),
      className: className.trim(),
    };
  });
</script>

<details
  {id}
  bind:open
  class={[
    "rounded-card border border-border-subtle bg-surface text-xs text-fg-secondary",
    resolved.className,
  ]}
>
  <summary
    class="flex min-h-11 sm:min-h-9 cursor-pointer list-none items-center justify-between gap-3
           rounded-card px-4 py-2 text-left [&::-webkit-details-marker]:hidden"
  >
    <span
      class="flex min-w-0 flex-col gap-0.5 sm:flex-row sm:flex-wrap sm:items-baseline sm:gap-x-2"
    >
      <span class="font-medium text-fg-primary">{resolved.title}</span>
      {#if resolved.summary !== null}
        <span class="font-normal text-fg-secondary">{resolved.summary}</span>
      {/if}
    </span>
    <svg
      class="h-4 w-4 shrink-0 text-fg-secondary transition-transform
             in-[details[open]>summary]:rotate-180"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.75"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M6 9l6 6 6-6" />
    </svg>
  </summary>
  <div class="px-4 pb-3 pt-1">
    {@render children()}
  </div>
</details>
