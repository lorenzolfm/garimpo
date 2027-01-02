<script module lang="ts">
  import { assertInvariant } from "$lib/invariant";

  export interface FocusContainmentTarget<TNode> {
    contains(node: TNode): boolean;
  }

  export function shouldCloseOverflowOnFocusOut<TNode>(
    isOpen: boolean,
    rootElement: FocusContainmentTarget<TNode> | undefined,
    relatedTarget: TNode | null,
  ): boolean {
    if (!isOpen) {
      return false;
    }
    if (rootElement === undefined || relatedTarget === null) {
      return false;
    }
    return !rootElement.contains(relatedTarget);
  }

  export interface OverflowKeydownEvent {
    readonly key: string;
    readonly defaultPrevented?: boolean;
    readonly isComposing?: boolean;
    readonly altKey?: boolean;
    readonly ctrlKey?: boolean;
    readonly metaKey?: boolean;
    readonly shiftKey?: boolean;
  }

  export function shouldCloseOverflowOnKeydown(
    isOpen: boolean,
    event: OverflowKeydownEvent,
    externalDialogOpen = false,
  ): boolean {
    assertInvariant(typeof isOpen === "boolean", "overflow open flag must be a boolean");
    assertInvariant(typeof event.key === "string", "keydown event key must be a string");
    assertInvariant(
      typeof externalDialogOpen === "boolean",
      "externalDialogOpen flag must be a boolean",
    );
    if (!isOpen || externalDialogOpen || event.defaultPrevented || event.isComposing) {
      return false;
    }
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
      return false;
    }
    return event.key === "Escape";
  }
</script>

<script lang="ts">
  import { tick } from "svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import {
    SLOT_STATE_VISUALS,
    batchKindLabel,
    formatDayHeader,
    formatShardLabel,
    formatSlotTimeRange,
    type BatchLaneCheckResult,
  } from "$lib/schedule";
  import {
    isSegmentExceedingBatchLane,
    segmentAriaLabel,
    type OverflowGroup,
  } from "$lib/week-calendar";

  interface Props {
    group: OverflowGroup;
    dateKey: string;
    browserTimeZone: string;
    selectedSlotId: string | null;
    batchLaneChecks?: ReadonlyMap<string, BatchLaneCheckResult>;
    slotHref: (slotPublicId: string) => string;
    onSelectSlot?: (trigger: HTMLElement) => void;
    topPx: number;
    opens: "up" | "down";
    align: "left" | "right";
  }

  let {
    group,
    dateKey,
    browserTimeZone,
    selectedSlotId,
    batchLaneChecks,
    slotHref,
    onSelectSlot,
    topPx,
    opens,
    align,
  }: Props = $props();

  let open = $state(false);
  let root = $state<HTMLDivElement | undefined>(undefined);
  let trigger = $state<HTMLButtonElement | undefined>(undefined);
  let closeButton = $state<HTMLButtonElement | undefined>(undefined);

  const header = $derived(formatDayHeader(dateKey));
  const popoverId = $derived(`${group.id}-popover`);
  const slotNoun = $derived(group.hiddenCount === 1 ? "slot" : "slots");

  async function toggleOpen() {
    if (open) {
      closeAndRestoreFocus();
      return;
    }
    open = true;
    await tick();
    if (open) {
      closeButton?.focus();
    }
  }

  function closeAndRestoreFocus() {
    open = false;
    trigger?.focus();
  }

  function handleFocusOut(event: FocusEvent) {
    const nextTarget = event.relatedTarget instanceof Node ? event.relatedTarget : null;
    if (shouldCloseOverflowOnFocusOut(open, root, nextTarget)) {
      open = false;
    }
  }

  function selectSlot() {
    open = false;
    if (trigger) {
      onSelectSlot?.(trigger);
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    const externalDialogOpen =
      typeof document !== "undefined" && hasExternalOpenDialog(document, root);
    if (shouldCloseOverflowOnKeydown(open, event, externalDialogOpen)) {
      event.preventDefault();
      event.stopPropagation();
      closeAndRestoreFocus();
    }
  }

  function handleWindowClick(event: MouseEvent) {
    const isInside = event.target instanceof Node && root?.contains(event.target);
    if (open && !isInside) {
      open = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} onclick={handleWindowClick} />

<div
  bind:this={root}
  onfocusout={handleFocusOut}
  class={["absolute right-1", open ? "z-40" : "z-30"]}
  style={`top: ${topPx.toFixed(1)}px;`}
>
  <Button
    bind:element={trigger}
    variant="plain"
    aria-expanded={open}
    aria-controls={popoverId}
    aria-haspopup="dialog"
    aria-label={`+${group.hiddenCount} more overlapping ${slotNoun} on ${header.fullLabel}`}
    onclick={() => void toggleOpen()}
    class="inline-flex min-h-11 items-center rounded-control border border-border-control
           bg-surface-elevated px-2.5 py-1 font-mono text-[11px] font-medium text-fg-primary
           shadow-sm hover:border-fg-secondary sm:min-h-9"
  >
    +{group.hiddenCount} more
  </Button>

  {#if open}
    <div
      id={popoverId}
      role="dialog"
      tabindex="-1"
      aria-label={`Overlapping slots on ${header.fullLabel}`}
      class={[
        "absolute max-h-[min(24rem,70vh)] w-72 max-w-[calc(100vw-2rem)] overflow-y-auto",
        "rounded-lg border border-border-strong bg-surface-elevated p-2.5 shadow-lg",
        opens === "up" ? "bottom-full mb-1.5" : "top-full mt-1.5",
        align === "right" ? "right-0" : "left-0",
      ]}
    >
      <div
        class="mb-2 flex items-center justify-between gap-2 border-b border-border-subtle pb-1.5"
      >
        <span class="text-xs font-semibold text-fg-primary">
          Overlapping slots · {header.weekdayShort}
          {header.monthDay}
        </span>
        <Button
          bind:element={closeButton}
          variant="plain"
          aria-label="Close overlapping slots"
          onclick={closeAndRestoreFocus}
          class="inline-flex min-h-11 items-center rounded px-2 py-1 text-xs text-fg-secondary
                 hover:text-fg-primary sm:min-h-9"
        >
          Close
        </Button>
      </div>
      <ul class="space-y-1.5">
        {#each group.segments as segment (segment.slot.publicId)}
          {@const slot = segment.slot}
          {@const visual = SLOT_STATE_VISUALS[segment.displayState]}
          {@const exceedsLane = isSegmentExceedingBatchLane(segment, batchLaneChecks)}
          {@const shardLabel = formatShardLabel(slot.shardIndex, slot.shardCount)}
          {@const selected = selectedSlotId === slot.publicId}
          <li>
            <a
              href={slotHref(slot.publicId)}
              data-sveltekit-reset="false"
              aria-current={selected ? "true" : undefined}
              aria-label={segmentAriaLabel(segment, browserTimeZone, {
                exceedsBatchLane: exceedsLane,
              })}
              onclick={selectSlot}
              class={[
                "block rounded-md border p-2 transition-colors",
                exceedsLane
                  ? "border-status-error-dot bg-status-error-bg hover:border-status-error-text"
                  : "border-border-control bg-surface hover:border-fg-secondary",
                selected && "ring-2 ring-fg-primary",
              ]}
            >
              <div class="flex flex-wrap items-center justify-between gap-1.5">
                <span class="truncate text-xs font-semibold text-fg-primary">
                  {slot.projectSlug}
                </span>
                <div class="flex flex-wrap items-center gap-1">
                  {#if exceedsLane}
                    <StatusBadge tone="error" label="Exceeds lane" size="sm" live={false} />
                  {/if}
                  <StatusBadge tone={visual.tone} label={visual.label} size="sm" live={false} />
                </div>
              </div>
              <div
                class="mt-1 flex flex-wrap items-center gap-1.5 font-mono text-[11px]
                       text-fg-secondary"
              >
                <span>{batchKindLabel(slot.kind)}</span>
                <span>·</span>
                <span>{formatSlotTimeRange(slot.startsAt, slot.endsAt, browserTimeZone)}</span>
                {#if shardLabel}
                  <StatusBadge tone="neutral" label={shardLabel} size="sm" live={false} />
                {/if}
              </div>
            </a>
          </li>
        {/each}
      </ul>
    </div>
  {/if}
</div>
