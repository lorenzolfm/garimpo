<script module lang="ts">
  import { assertInvariant } from "$lib/invariant";

  export type OverlayVariant = "modal" | "drawer";
  export type OverlaySize = "md" | "lg" | "wide";

  export interface OverlayKeydownEvent {
    readonly key: string;
    readonly defaultPrevented: boolean;
    readonly isComposing?: boolean;
    readonly altKey: boolean;
    readonly ctrlKey: boolean;
    readonly metaKey: boolean;
    readonly shiftKey: boolean;
  }

  export type OverlayKeydownAction = "ignore" | "escape" | "trap-tab";

  export function classifyOverlayKeydown(
    open: boolean,
    event: OverlayKeydownEvent,
  ): OverlayKeydownAction {
    assertInvariant(typeof open === "boolean", "overlay open flag must be a boolean");
    assertInvariant(typeof event.key === "string", "keydown event key must be a string");
    if (!open || event.defaultPrevented || event.isComposing) {
      return "ignore";
    }
    if (
      event.key === "Escape" &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey
    ) {
      return "escape";
    }
    if (event.key === "Tab") {
      return "trap-tab";
    }
    return "ignore";
  }

  export function shouldCloseOnBackdropClick(
    startedInside: boolean,
    targetMatchesCurrentTarget: boolean,
    submitting: boolean,
  ): boolean {
    assertInvariant(typeof startedInside === "boolean", "startedInside must be a boolean");
    assertInvariant(
      typeof targetMatchesCurrentTarget === "boolean",
      "targetMatchesCurrentTarget must be a boolean",
    );
    assertInvariant(typeof submitting === "boolean", "submitting must be a boolean");
    return !startedInside && targetMatchesCurrentTarget && !submitting;
  }
</script>

<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import type { ClassValue } from "svelte/elements";
  import { trapDialogTabKey } from "$lib/focus-trap";
  import { lockDocumentScroll } from "$lib/keyboard-shortcuts";
  import Button from "./Button.svelte";

  interface Props {
    open: boolean;
    variant?: OverlayVariant;
    size?: OverlaySize;
    title: string;
    titleId?: string;
    description?: string;
    descriptionId?: string;
    descriptionClass?: ClassValue;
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

  const uid = $props.id();
  const resolvedTitle = $derived.by(() => {
    const trimmed = title.trim();
    assertInvariant(trimmed.length > 0, "OverlaySurface title must be non-empty");
    return title;
  });
  const resolvedTitleId = $derived.by(() => {
    const id = titleId ?? `${uid}-title`;
    assertInvariant(id.trim().length > 0, "OverlaySurface titleId must be non-empty");
    return id;
  });
  const trimmedDescription = $derived(description.trim());
  const resolvedDescriptionId = $derived(
    trimmedDescription.length > 0 ? (descriptionId ?? `${uid}-description`) : undefined,
  );
  const resolvedCloseLabel = $derived.by(() => {
    const label = closeLabel ?? (variant === "drawer" ? "Close drawer" : "Close modal");
    assertInvariant(label.trim().length > 0, "OverlaySurface closeLabel must be non-empty");
    return label;
  });
  const resolvedSizeClass = $derived.by(() => {
    assertInvariant(
      variant === "modal" || variant === "drawer",
      `unexpected OverlaySurface variant: ${String(variant)}`,
    );
    assertInvariant(
      Object.hasOwn(modalSizeClasses, size),
      `unexpected OverlaySurface size: ${String(size)}`,
    );
    return variant === "drawer" ? drawerSizeClasses[size] : modalSizeClasses[size];
  });

  type OverlayFocusSession =
    | { readonly kind: "closed" }
    | {
        readonly kind: "open";
        readonly epoch: number;
        readonly previouslyFocused: HTMLElement | null;
      };

  let focusSession: OverlayFocusSession = { kind: "closed" };
  let nextOpenEpoch = 0;
  let pointerDownInside = false;

  function openFocusSession(): number {
    assertInvariant(
      focusSession.kind === "closed",
      "opening OverlaySurface focus session while already open",
    );
    nextOpenEpoch += 1;
    const epoch = nextOpenEpoch;
    assertInvariant(epoch > 0, "OverlaySurface open epoch must stay positive");
    const active =
      typeof document !== "undefined" && document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    const previouslyFocused = active !== null && !panelElement?.contains(active) ? active : null;
    focusSession = { kind: "open", epoch, previouslyFocused };
    pointerDownInside = false;
    return epoch;
  }

  function closeFocusSession() {
    if (focusSession.kind !== "open") {
      return;
    }
    const target = focusSession.previouslyFocused;
    focusSession = { kind: "closed" };
    nextOpenEpoch += 1;
    pointerDownInside = false;
    if (restoreFocus && target !== null && target.isConnected) {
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
    closeFocusSession();
  });

  $effect(() => {
    if (open && focusSession.kind === "closed") {
      const currentOpenEpoch = openFocusSession();
      if (typeof document !== "undefined") {
        void tick().then(() => {
          if (focusSession.kind !== "open" || focusSession.epoch !== currentOpenEpoch || !open) {
            return;
          }
          if (initialFocus !== null) {
            if (initialFocus.isConnected) {
              initialFocus.focus();
            }
            return;
          }
          const active = document.activeElement;
          if (
            panelElement?.isConnected &&
            !(active instanceof Node && panelElement.contains(active))
          ) {
            panelElement.focus();
          }
        });
      }
    } else if (!open && focusSession.kind === "open") {
      closeFocusSession();
    }
  });

  function handleKeydown(event: KeyboardEvent) {
    const action = classifyOverlayKeydown(open, event);
    if (action === "ignore") {
      return;
    }
    if (action === "escape") {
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
    if (event.button !== 0) {
      return;
    }
    pointerDownInside = event.target !== event.currentTarget;
  }

  function handleBackdropClick(event: MouseEvent) {
    const startedInside = pointerDownInside;
    pointerDownInside = false;
    if (
      shouldCloseOnBackdropClick(startedInside, event.target === event.currentTarget, submitting)
    ) {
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
        {resolvedTitle}
      </h2>
      {#if trimmedDescription.length > 0}
        <p id={resolvedDescriptionId} class={["mt-1 text-xs text-fg-secondary", descriptionClass]}>
          {trimmedDescription}
        </p>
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

  <div class={["min-h-0 flex-1", bodyClass, "overscroll-contain"]}>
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
          resolvedSizeClass,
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
          resolvedSizeClass,
        ]}
      >
        {@render surfaceInner()}
      </div>
    {/if}
  </div>
{/if}
