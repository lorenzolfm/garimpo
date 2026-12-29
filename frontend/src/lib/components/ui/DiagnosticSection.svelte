<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    meta?: string | Snippet;
    badges?: Snippet;
    alert?: Snippet;
    disclosureLabel?: string;
    disclosureMeta?: string;
    disclosureOpen?: boolean;
    onDisclosureToggle?: (open: boolean) => void;
    disclosure?: Snippet;
    children?: Snippet;
    ariaLabel?: string;
    class?: string;
  }

  const uid = $props.id();

  let {
    title,
    meta,
    badges,
    alert,
    disclosureLabel,
    disclosureMeta,
    disclosureOpen = false,
    onDisclosureToggle,
    disclosure,
    children,
    ariaLabel,
    class: className = "",
  }: Props = $props();

  const headingId = `${uid}-heading`;

  const resolvedTitle = $derived.by(() => {
    const trimmed = title.trim();
    if (trimmed.length === 0) {
      throw new Error("Invariant violation: DiagnosticSection title must be non-empty");
    }
    return trimmed;
  });

  function handleDisclosureToggle(event: Event & { currentTarget: HTMLDetailsElement }) {
    onDisclosureToggle?.(event.currentTarget.open);
  }
</script>

<section
  aria-label={ariaLabel}
  aria-labelledby={ariaLabel === undefined ? headingId : undefined}
  class={["space-y-3 border-b border-border-subtle px-5 py-4 text-sm", className]}
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
      <h3
        id={headingId}
        class="font-mono text-xs font-semibold tracking-wide text-fg-primary uppercase"
      >
        {resolvedTitle}
      </h3>
      {#if typeof meta === "string"}
        {#if meta.length > 0}
          <span class="font-mono text-xs text-fg-secondary tabular-nums">{meta}</span>
        {/if}
      {:else if meta}
        <span class="font-mono text-xs text-fg-secondary tabular-nums">{@render meta()}</span>
      {/if}
    </div>

    {#if badges}
      <div class="flex flex-wrap items-center gap-2">
        {@render badges()}
      </div>
    {/if}
  </div>

  {#if alert}
    {@render alert()}
  {/if}

  {#if disclosure && disclosureLabel}
    <details
      open={disclosureOpen}
      ontoggle={handleDisclosureToggle}
      class="group overflow-hidden rounded-control border border-border-subtle bg-surface"
    >
      <summary
        class="flex cursor-pointer list-none items-center justify-between gap-3
               bg-surface-header/40 px-3 py-2 font-mono text-xs font-medium text-fg-primary
               transition-colors select-none hover:bg-surface-subtle
               [&::-webkit-details-marker]:hidden"
      >
        <span class="flex items-center gap-1.5">
          <svg
            aria-hidden="true"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            class="h-3.5 w-3.5 shrink-0 text-fg-muted transition-transform group-open:rotate-90"
          >
            <path d="M6 3.5L10.5 8L6 12.5" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span class="tabular-nums">{disclosureLabel}</span>
        </span>
        {#if disclosureMeta}
          <span class="font-mono text-xs font-normal text-fg-secondary tabular-nums">
            {disclosureMeta}
          </span>
        {/if}
      </summary>
      <div class="border-t border-border-subtle">
        {@render disclosure()}
      </div>
    </details>
  {/if}

  {#if children}
    {@render children()}
  {/if}
</section>
