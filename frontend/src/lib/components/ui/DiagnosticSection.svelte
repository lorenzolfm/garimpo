<script module lang="ts">
  import type { Snippet } from "svelte";

  export type DiagnosticSectionSpacing = "default" | "relaxed";

  export interface DiagnosticSectionDisclosure {
    readonly label: string;
    readonly meta?: string;
    readonly open?: boolean;
    readonly onToggle?: (open: boolean) => void;
    readonly content: Snippet;
  }
</script>

<script lang="ts">
  import type { ClassValue } from "svelte/elements";
  import { assertInvariant } from "$lib/invariant";

  interface Props {
    title: string;
    meta?: string | Snippet;
    badges?: Snippet;
    alert?: Snippet;
    disclosure?: DiagnosticSectionDisclosure;
    children?: Snippet;
    ariaLabel?: string;
    spacing?: DiagnosticSectionSpacing;
    class?: ClassValue;
  }

  const spacingClasses: Record<DiagnosticSectionSpacing, string> = {
    default: "space-y-3",
    relaxed: "space-y-4",
  };

  const uid = $props.id();

  let {
    title,
    meta,
    badges,
    alert,
    disclosure,
    children,
    ariaLabel,
    spacing = "default",
    class: className = "",
  }: Props = $props();

  const headingId = `${uid}-heading`;

  const resolved = $derived.by(() => {
    assertInvariant(
      typeof title === "string" && title.trim().length > 0,
      "DiagnosticSection title must be non-empty",
    );
    assertInvariant(
      Object.hasOwn(spacingClasses, spacing),
      `unknown DiagnosticSectionSpacing ${String(spacing)}`,
    );
    let resolvedAriaLabel: string | undefined;
    if (ariaLabel !== undefined) {
      assertInvariant(
        typeof ariaLabel === "string" && ariaLabel.trim().length > 0,
        "DiagnosticSection ariaLabel must be non-empty when provided",
      );
      resolvedAriaLabel = ariaLabel.trim();
    }
    let resolvedMeta: string | Snippet | undefined;
    if (typeof meta === "string") {
      assertInvariant(
        meta.trim().length > 0,
        "DiagnosticSection meta must be non-empty when provided",
      );
      resolvedMeta = meta.trim();
    } else if (meta !== undefined) {
      assertInvariant(
        typeof meta === "function",
        "DiagnosticSection meta must be a string or snippet",
      );
      resolvedMeta = meta;
    }
    let resolvedDisclosure:
      | {
          readonly label: string;
          readonly meta: string | undefined;
          readonly open: boolean;
          readonly content: Snippet;
        }
      | undefined;
    if (disclosure !== undefined) {
      assertInvariant(
        typeof disclosure.label === "string" && disclosure.label.trim().length > 0,
        "DiagnosticSection disclosure label must be non-empty",
      );
      assertInvariant(
        typeof disclosure.content === "function",
        "DiagnosticSection disclosure content must be a snippet",
      );
      if (disclosure.open !== undefined) {
        assertInvariant(
          typeof disclosure.open === "boolean",
          "DiagnosticSection disclosure open must be a boolean when provided",
        );
      }
      let disclosureMeta: string | undefined;
      if (disclosure.meta !== undefined) {
        assertInvariant(
          typeof disclosure.meta === "string" && disclosure.meta.trim().length > 0,
          "DiagnosticSection disclosure meta must be non-empty when provided",
        );
        disclosureMeta = disclosure.meta.trim();
      }
      resolvedDisclosure = {
        label: disclosure.label.trim(),
        meta: disclosureMeta,
        open: disclosure.open ?? false,
        content: disclosure.content,
      };
    }
    return {
      title: title.trim(),
      ariaLabel: resolvedAriaLabel,
      meta: resolvedMeta,
      spacingClass: spacingClasses[spacing],
      disclosure: resolvedDisclosure,
    };
  });

  function handleDisclosureToggle(event: Event & { currentTarget: HTMLDetailsElement }) {
    assertInvariant(
      typeof event.currentTarget?.open === "boolean",
      "DiagnosticSection disclosure toggle requires a details element",
    );
    disclosure?.onToggle?.(event.currentTarget.open);
  }
</script>

<section
  aria-label={resolved.ariaLabel}
  aria-labelledby={resolved.ariaLabel === undefined ? headingId : undefined}
  class={[resolved.spacingClass, "border-b border-border-subtle px-5 py-4 text-sm", className]}
>
  <div class="flex flex-wrap items-center justify-between gap-3">
    <div class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
      <h3
        id={headingId}
        class="font-mono text-xs font-semibold tracking-wide text-fg-primary uppercase"
      >
        {resolved.title}
      </h3>
      {#if typeof resolved.meta === "string"}
        <span class="font-mono text-xs text-fg-secondary tabular-nums">{resolved.meta}</span>
      {:else if resolved.meta}
        <span class="font-mono text-xs text-fg-secondary tabular-nums">
          {@render resolved.meta()}
        </span>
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

  {#if resolved.disclosure}
    <details
      open={resolved.disclosure.open}
      ontoggle={handleDisclosureToggle}
      class="group rounded-control border border-border-subtle bg-surface"
    >
      <summary
        class="flex min-h-11 cursor-pointer list-none items-center justify-between gap-3
               rounded-control bg-surface-header/40 px-3 py-2 font-mono text-xs font-medium
               text-fg-primary transition-colors select-none hover:bg-surface-subtle
               group-open:rounded-b-none sm:min-h-9 [&::-webkit-details-marker]:hidden"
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
          <span class="tabular-nums">{resolved.disclosure.label}</span>
        </span>
        {#if resolved.disclosure.meta}
          <span class="font-mono text-xs font-normal text-fg-secondary tabular-nums">
            {resolved.disclosure.meta}
          </span>
        {/if}
      </summary>
      <div class="overflow-hidden rounded-b-control border-t border-border-subtle">
        {@render resolved.disclosure.content()}
      </div>
    </details>
  {/if}

  {#if children}
    {@render children()}
  {/if}
</section>
