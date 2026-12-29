<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import type { ClassValue } from "svelte/elements";
  import { trapDialogTabKey } from "$lib/focus-trap";
  import { lockDocumentScroll } from "$lib/keyboard-shortcuts";
  import Button from "./Button.svelte";

  export type OverlayVariant = "modal" | "drawer";
  export type OverlaySize = "md" | "lg" | "wide";

  interface Props {
    open: boolean;
    variant?: OverlayVariant;
    size?: OverlaySize;
    title: string;
    titleId?: string;
    description?: string;
    descriptionId?: string;
    descriptionClass?: ClassValue;
    subtitle?: Snippet;
    closeLabel?: string;
    submitting?: boolean;
    initialFocus?: HTMLElement | null;
    restoreFocus?: boolean;
    bodyClass?: ClassValue;
    panelElement?: HTMLElement | null;
    onClose: () => void;
    onEscape?: () => boolean;
    children: Snippet;
    footer?: Snippet;
  }

  let {
    open,
    variant = "modal",
    size = "md",
    title,
    titleId,
    description = "",
    descriptionId,
    descriptionClass = "",
    subtitle,
    closeLabel,
    submitting = false,
    initialFocus = null,
    restoreFocus = true,
    bodyClass = "overflow-y-auto px-6 py-5",
    panelElement = $bindable<HTMLElement | null>(null),
    onClose,
    onEscape,
    children,
    footer,
  }: Props = $props();

  const uid = $props.id();
  const resolvedTitleId = $derived(titleId ?? `${uid}-title`);
  const hasDescription = $derived(Boolean(description) || subtitle !== undefined);
  const resolvedDescriptionId = $derived(
    hasDescription ? (descriptionId ?? `${uid}-description`) : undefined,
  );
  const resolvedCloseLabel = $derived(
    closeLabel ?? (variant === "drawer" ? "Close drawer" : "Close modal"),
  );

  const modalSizeClasses: Record<OverlaySize, string> = {
    md: "max-w-md",
    lg: "max-w-[480px]",
    wide: "max-w-2xl",
  };

  const drawerSizeClasses: Record<OverlaySize, string> = {
    md: "w-[420px] max-w-full",
    lg: "w-[480px] max-w-full",
    wide: "w-[42rem] max-w-full",
  };

  let wasOpen = false;
  let openEpoch = 0;
  let previouslyFocused: HTMLElement | null = null;
  let focusRestored = false;
  let pointerDownInside = false;

  function restorePreviousFocus() {
    if (!restoreFocus || focusRestored) {
      return;
    }
    focusRestored = true;
    const target = previouslyFocused;
    previouslyFocused = null;
    if (target && target.isConnected) {
      target.focus();
    }
  }

  $effect(() => {
    if (!open || typeof document === "undefined") {
      return;
    }
    return lockDocumentScroll(document);
  });

  $effect(() => () => {
    openEpoch += 1;
    if (wasOpen) {
      restorePreviousFocus();
    }
  });

  $effect(() => {
    if (open && !wasOpen) {
      const currentOpenEpoch = ++openEpoch;
      focusRestored = false;
      pointerDownInside = false;
      if (typeof document !== "undefined") {
        previouslyFocused =
          document.activeElement instanceof HTMLElement ? document.activeElement : null;
        void tick().then(() => {
          if (currentOpenEpoch !== openEpoch || !open) {
            return;
          }
          const focusTarget = initialFocus ?? panelElement;
          if (focusTarget?.isConnected) {
            focusTarget.focus();
          }
        });
      }
    } else if (!open && wasOpen) {
      openEpoch += 1;
      pointerDownInside = false;
      restorePreviousFocus();
    }
    wasOpen = open;
  });

  function handleKeydown(event: KeyboardEvent) {
    if (!open) {
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      if (submitting) {
        return;
      }
      if (onEscape?.()) {
        return;
      }
      onClose();
      return;
    }
    trapDialogTabKey(event, panelElement);
  }

  function handleBackdropPointerDown(event: PointerEvent) {
    pointerDownInside = event.target !== event.currentTarget;
  }

  function handleBackdropClick(event: MouseEvent) {
    const startedInside = pointerDownInside;
    pointerDownInside = false;
    if (!startedInside && event.target === event.currentTarget && !submitting) {
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#snippet surfaceInner()}
  <div
    class="flex shrink-0 items-start justify-between gap-4 border-b border-border-subtle px-6
           pt-5 pb-4"
  >
    <div class="min-w-0">
      <h2
        id={resolvedTitleId}
        tabindex="-1"
        class="text-base font-semibold tracking-tight text-fg-primary"
      >
        {title}
      </h2>
      {#if description}
        <p id={resolvedDescriptionId} class={["mt-1 text-xs text-fg-secondary", descriptionClass]}>
          {description}
        </p>
      {:else if subtitle}
        <div id={resolvedDescriptionId} class="mt-1">
          {@render subtitle()}
        </div>
      {/if}
    </div>
    <Button
      type="button"
      variant="secondary"
      size="md"
      class="min-h-11 min-w-11 shrink-0"
      aria-label={resolvedCloseLabel}
      disabled={submitting}
      onclick={onClose}
    >
      <span aria-hidden="true" class="text-base leading-none">×</span>
    </Button>
  </div>

  <div class={["min-h-0 flex-1", bodyClass]}>
    {@render children()}
  </div>

  {#if footer}
    <div
      class="flex shrink-0 items-center justify-between gap-3 border-t border-border-subtle
             bg-surface-subtle/60 px-6 py-4"
    >
      {@render footer()}
    </div>
  {/if}
{/snippet}

{#if open}
  <div
    class={[
      "fixed inset-0 z-50 m-0 bg-surface-overlay backdrop-blur-xs",
      variant === "drawer"
        ? "flex items-stretch justify-end"
        : "flex items-center justify-center p-4",
    ]}
    role="presentation"
    onpointerdown={handleBackdropPointerDown}
    onclick={handleBackdropClick}
  >
    {#if variant === "drawer"}
      <dialog
        bind:this={panelElement}
        open
        tabindex="-1"
        aria-modal="true"
        aria-labelledby={resolvedTitleId}
        aria-describedby={resolvedDescriptionId}
        class={[
          "static m-0 flex h-dvh max-h-dvh flex-col overflow-hidden border-0 border-l",
          "border-border-default bg-surface p-0 text-fg-primary shadow-2xl",
          drawerSizeClasses[size],
        ]}
      >
        {@render surfaceInner()}
      </dialog>
    {:else}
      <div
        bind:this={panelElement}
        tabindex="-1"
        role="dialog"
        aria-modal="true"
        aria-labelledby={resolvedTitleId}
        aria-describedby={resolvedDescriptionId}
        class={[
          "surface-card flex max-h-[calc(100dvh-2rem)] w-full flex-col overflow-hidden",
          "rounded-card border border-border-default text-fg-primary shadow-2xl",
          modalSizeClasses[size],
        ]}
      >
        {@render surfaceInner()}
      </div>
    {/if}
  </div>
{/if}
