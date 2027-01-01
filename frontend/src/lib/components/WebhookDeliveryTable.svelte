<script module lang="ts">
  import { assertInvariant, assertNever } from "$lib/invariant";

  export const INSPECT_SUBMISSIONS_MAX = 200;

  export type ReplayState =
    | { readonly phase: "idle" }
    | { readonly phase: "confirming"; readonly deliveryId: string }
    | { readonly phase: "submitting"; readonly deliveryId: string };

  export const IDLE_REPLAY_STATE: ReplayState = Object.freeze({ phase: "idle" });

  export type EscapeAction =
    | { readonly kind: "cancel-replay"; readonly deliveryId: string }
    | { readonly kind: "hide-payload"; readonly deliveryId: string }
    | null;

  export interface WebhookEscapeKeyEvent {
    readonly key: string;
    readonly altKey: boolean;
    readonly ctrlKey: boolean;
    readonly metaKey: boolean;
    readonly shiftKey: boolean;
    readonly isComposing: boolean;
    readonly defaultPrevented: boolean;
  }

  export interface ActiveInspectTarget {
    readonly deliveryId: string;
    readonly token: number;
  }

  export interface InspectSubmissionState {
    readonly pendingTokens: ReadonlyMap<string, number>;
    readonly nextToken: number;
    readonly active: ActiveInspectTarget | null;
  }

  export interface FocusableElementLike {
    focus(): void;
  }

  export interface ElementLookupLike {
    getElementById(id: string): FocusableElementLike | null;
  }

  function assertValidDeliveryId(deliveryId: string): void {
    assertInvariant(
      typeof deliveryId === "string" && deliveryId.length > 0,
      "webhook deliveryId must be a non-empty string",
    );
    assertInvariant(
      !/\s/.test(deliveryId),
      `webhook deliveryId must not contain whitespace: ${JSON.stringify(deliveryId)}`,
    );
  }

  function assertPositiveToken(token: number, label: string): void {
    assertInvariant(
      Number.isSafeInteger(token) && token >= 1,
      `${label} must be a positive safe integer, got ${String(token)}`,
    );
  }

  function assertValidReplayState(state: ReplayState): void {
    assertInvariant(state !== null && typeof state === "object", "replayState must be an object");
    switch (state.phase) {
      case "idle":
        return;
      case "confirming":
      case "submitting":
        assertValidDeliveryId(state.deliveryId);
        return;
      default:
        assertNever(state, "replayState");
    }
  }

  function assertValidInspectSubmissionState(state: InspectSubmissionState): void {
    assertInvariant(
      state !== null && typeof state === "object",
      "inspectSubmissionState must be an object",
    );
    assertInvariant(
      state.pendingTokens instanceof Map,
      "inspectSubmissionState.pendingTokens must be a Map",
    );
    assertInvariant(
      state.pendingTokens.size <= INSPECT_SUBMISSIONS_MAX,
      `inspectSubmissionState pending count ${state.pendingTokens.size} ` +
        `exceeds ${INSPECT_SUBMISSIONS_MAX}`,
    );
    assertPositiveToken(state.nextToken, "inspectSubmissionState.nextToken");
    if (state.active !== null) {
      assertValidDeliveryId(state.active.deliveryId);
      assertPositiveToken(state.active.token, "inspectSubmissionState.active.token");
      assertInvariant(
        state.active.token < state.nextToken,
        `active inspect token ${state.active.token} must precede nextToken ${state.nextToken}`,
      );
    }
  }

  function deliveryElementId(prefix: string, deliveryId: string): string {
    assertInvariant(
      prefix.length > 0 && !/\s/.test(prefix),
      `element id prefix must be non-empty without whitespace: ${JSON.stringify(prefix)}`,
    );
    assertValidDeliveryId(deliveryId);
    const id = `${prefix}-${deliveryId}`;
    assertInvariant(id.startsWith(`${prefix}-`), "element id must start with prefix");
    return id;
  }

  export function inspectTriggerId(deliveryId: string): string {
    return deliveryElementId("inspect-webhook", deliveryId);
  }

  export function payloadPanelId(deliveryId: string): string {
    return deliveryElementId("payload-webhook", deliveryId);
  }

  export function payloadViewerId(deliveryId: string): string {
    return deliveryElementId("payload-viewer-webhook", deliveryId);
  }

  export function hidePayloadId(deliveryId: string): string {
    return deliveryElementId("hide-payload-webhook", deliveryId);
  }

  export function replayTriggerId(deliveryId: string): string {
    return deliveryElementId("replay-webhook", deliveryId);
  }

  export function replayCancelId(deliveryId: string): string {
    return deliveryElementId("cancel-replay-webhook", deliveryId);
  }

  export function createInspectSubmissionState(): InspectSubmissionState {
    const state: InspectSubmissionState = {
      pendingTokens: new Map(),
      nextToken: 1,
      active: null,
    };
    assertValidInspectSubmissionState(state);
    return state;
  }

  export function beginInspectSubmission(
    state: InspectSubmissionState,
    deliveryId: string,
  ): { readonly state: InspectSubmissionState; readonly token: number } {
    assertValidInspectSubmissionState(state);
    assertValidDeliveryId(deliveryId);
    assertInvariant(
      !state.pendingTokens.has(deliveryId),
      `inspect submission already pending for delivery ${deliveryId}`,
    );
    assertInvariant(
      state.pendingTokens.size < INSPECT_SUBMISSIONS_MAX,
      `inspect submission limit ${INSPECT_SUBMISSIONS_MAX} reached`,
    );
    const token = state.nextToken;
    const nextToken = token + 1;
    assertPositiveToken(nextToken, "next inspect token");
    const nextPending = new Map(state.pendingTokens);
    nextPending.set(deliveryId, token);
    const nextState: InspectSubmissionState = {
      pendingTokens: nextPending,
      nextToken,
      active: { deliveryId, token },
    };
    assertValidInspectSubmissionState(nextState);
    return { state: nextState, token };
  }

  export function finishInspectSubmission(
    state: InspectSubmissionState,
    deliveryId: string,
    token: number,
  ): InspectSubmissionState {
    assertValidInspectSubmissionState(state);
    assertValidDeliveryId(deliveryId);
    assertPositiveToken(token, "finishInspectSubmission token");
    const pendingToken = state.pendingTokens.get(deliveryId);
    assertInvariant(
      pendingToken === token,
      `expected pending inspect token ${token} for ${deliveryId}, found ${String(pendingToken)}`,
    );
    const nextPending = new Map(state.pendingTokens);
    nextPending.delete(deliveryId);
    const nextState: InspectSubmissionState = {
      pendingTokens: nextPending,
      nextToken: state.nextToken,
      active: state.active,
    };
    assertValidInspectSubmissionState(nextState);
    return nextState;
  }

  export function cancelActiveInspectForDelivery(
    state: InspectSubmissionState,
    deliveryId: string,
  ): InspectSubmissionState {
    assertValidInspectSubmissionState(state);
    assertValidDeliveryId(deliveryId);
    if (state.active === null || state.active.deliveryId !== deliveryId) {
      return state;
    }
    const nextState: InspectSubmissionState = {
      pendingTokens: state.pendingTokens,
      nextToken: state.nextToken,
      active: null,
    };
    assertValidInspectSubmissionState(nextState);
    return nextState;
  }

  export function clearActiveInspectSubmission(
    state: InspectSubmissionState,
  ): InspectSubmissionState {
    assertValidInspectSubmissionState(state);
    if (state.active === null) {
      return state;
    }
    const nextState: InspectSubmissionState = {
      pendingTokens: state.pendingTokens,
      nextToken: state.nextToken,
      active: null,
    };
    assertValidInspectSubmissionState(nextState);
    return nextState;
  }

  export function isDeliveryInspecting(state: InspectSubmissionState, deliveryId: string): boolean {
    assertValidInspectSubmissionState(state);
    assertValidDeliveryId(deliveryId);
    return state.pendingTokens.has(deliveryId);
  }

  export function isLatestInspectSubmission(state: InspectSubmissionState, token: number): boolean {
    assertValidInspectSubmissionState(state);
    assertPositiveToken(token, "isLatestInspectSubmission token");
    return state.active !== null && state.active.token === token;
  }

  export function openReplayConfirmation(state: ReplayState, deliveryId: string): ReplayState {
    assertValidReplayState(state);
    assertValidDeliveryId(deliveryId);
    if (state.phase === "submitting") {
      return state;
    }
    return { phase: "confirming", deliveryId };
  }

  export function cancelReplayConfirmation(state: ReplayState, deliveryId: string): ReplayState {
    assertValidReplayState(state);
    assertValidDeliveryId(deliveryId);
    if (state.phase === "confirming" && state.deliveryId === deliveryId) {
      return IDLE_REPLAY_STATE;
    }
    return state;
  }

  export function beginReplaySubmission(
    state: ReplayState,
    deliveryId: string,
  ): ReplayState | null {
    assertValidReplayState(state);
    assertValidDeliveryId(deliveryId);
    if (state.phase !== "confirming" || state.deliveryId !== deliveryId) {
      return null;
    }
    return { phase: "submitting", deliveryId };
  }

  export function finishReplaySubmission(state: ReplayState, deliveryId: string): ReplayState {
    assertValidReplayState(state);
    assertValidDeliveryId(deliveryId);
    assertInvariant(
      state.phase === "submitting" && state.deliveryId === deliveryId,
      `cannot finish replay for ${deliveryId} while replayState is ${state.phase}`,
    );
    return IDLE_REPLAY_STATE;
  }

  export function shouldHandleWebhookEscapeKeydown(
    event: WebhookEscapeKeyEvent,
    hasExternalDialog: boolean,
  ): boolean {
    assertInvariant(typeof event.key === "string", "keydown event.key must be a string");
    assertInvariant(typeof hasExternalDialog === "boolean", "hasExternalDialog must be a boolean");
    if (hasExternalDialog) {
      return false;
    }
    if (event.key !== "Escape") {
      return false;
    }
    if (event.defaultPrevented || event.isComposing) {
      return false;
    }
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
      return false;
    }
    return true;
  }

  export function resolveEscapeAction(
    replayState: ReplayState,
    visibleInspectedDeliveryId: string | null,
  ): EscapeAction {
    assertValidReplayState(replayState);
    if (visibleInspectedDeliveryId !== null) {
      assertValidDeliveryId(visibleInspectedDeliveryId);
    }
    if (replayState.phase === "confirming") {
      return { kind: "cancel-replay", deliveryId: replayState.deliveryId };
    }
    if (visibleInspectedDeliveryId !== null) {
      return { kind: "hide-payload", deliveryId: visibleInspectedDeliveryId };
    }
    return null;
  }

  function defaultElementLookup(): ElementLookupLike | null {
    return typeof document === "undefined" ? null : document;
  }

  function focusElementById(
    elementId: string,
    root: ElementLookupLike | null = defaultElementLookup(),
  ): string | null {
    assertInvariant(
      elementId.length > 0 && !/\s/.test(elementId),
      `focus element id must be non-empty without whitespace: ${JSON.stringify(elementId)}`,
    );
    if (root === null) {
      return null;
    }
    assertInvariant(
      typeof root.getElementById === "function",
      "focus root must implement getElementById",
    );
    const target = root.getElementById(elementId);
    if (target) {
      target.focus();
      return elementId;
    }
    return null;
  }

  export function focusPayloadPanel(
    deliveryId: string,
    root: ElementLookupLike | null = defaultElementLookup(),
  ): string | null {
    assertValidDeliveryId(deliveryId);
    const focusedViewer = focusElementById(payloadViewerId(deliveryId), root);
    if (focusedViewer !== null) {
      return focusedViewer;
    }
    return focusElementById(hidePayloadId(deliveryId), root);
  }

  export function focusInspectTrigger(
    deliveryId: string,
    root: ElementLookupLike | null = defaultElementLookup(),
  ): string | null {
    assertValidDeliveryId(deliveryId);
    return focusElementById(inspectTriggerId(deliveryId), root);
  }

  export function focusReplayCancel(
    deliveryId: string,
    root: ElementLookupLike | null = defaultElementLookup(),
  ): string | null {
    assertValidDeliveryId(deliveryId);
    return focusElementById(replayCancelId(deliveryId), root);
  }

  export function focusReplayTrigger(
    deliveryId: string,
    root: ElementLookupLike | null = defaultElementLookup(),
  ): string | null {
    assertValidDeliveryId(deliveryId);
    return focusElementById(replayTriggerId(deliveryId), root);
  }
</script>

<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { tick, untrack } from "svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { hasExternalOpenDialog } from "$lib/keyboard-shortcuts";
  import {
    PAYLOAD_MISSING_REASON,
    WEBHOOK_STATUS_OPTIONS,
    formatPayloadBytes,
    formatWebhookPayload,
    inspectDisabledReason,
    replayDisabledReason,
    resolveWebhookEventOptions,
    shortSha,
    webhookPageHref,
    webhookStatusMeta,
    type WebhookDeliveriesLoadState,
    type WebhookDeliveryDetailView,
    type WebhookDeliveryStatusName,
    type WebhookDeliveryView,
  } from "$lib/webhooks";

  export interface WebhookActionForm {
    intent?: "inspect" | "replay" | "error";
    problem?: string;
    inspected?: WebhookDeliveryDetailView;
    replayed?: WebhookDeliveryView;
    replayedSourceId?: string;
  }

  interface Props {
    mode: "project" | "unmatched";
    basePath: string;
    deliveriesState: WebhookDeliveriesLoadState;
    selectedStatus: WebhookDeliveryStatusName | null;
    selectedEvent: string | null;
    beforeDeliveryId: string | null;
    form: WebhookActionForm | null;
  }

  let {
    mode,
    basePath,
    deliveriesState,
    selectedStatus,
    selectedEvent,
    beforeDeliveryId,
    form,
  }: Props = $props();

  let statusFilter = $derived(selectedStatus ?? "");
  let eventFilter = $derived(selectedEvent ?? "");
  let eventOptions = $derived(resolveWebhookEventOptions(selectedEvent));
  let inspectedDelivery = $derived(form?.intent === "inspect" ? (form.inspected ?? null) : null);
  let dismissedInspection = $state.raw<WebhookDeliveryDetailView | null>(null);
  let visibleInspectedDelivery = $derived(
    inspectedDelivery === dismissedInspection ? null : inspectedDelivery,
  );
  let renderedInspectedDeliveryId = $derived(
    visibleInspectedDelivery !== null &&
      deliveriesState.kind === "loaded" &&
      deliveriesState.deliveries.some(
        (delivery) => delivery.deliveryId === visibleInspectedDelivery.delivery.deliveryId,
      )
      ? visibleInspectedDelivery.delivery.deliveryId
      : null,
  );
  let inspectedPrettyJson = $derived(
    visibleInspectedDelivery ? formatWebhookPayload(visibleInspectedDelivery.payloadJson) : null,
  );
  let olderCursor = $derived(
    deliveriesState.kind === "loaded" ? deliveriesState.nextBeforeDeliveryId : null,
  );
  let listHref = $derived(pageHref(beforeDeliveryId));
  let inspectSubmissions = $state.raw<InspectSubmissionState>(createInspectSubmissionState());
  let replayState = $state.raw<ReplayState>(IDLE_REPLAY_STATE);
  let previousListHref: string | null = null;
  let destroyed = false;
  let focusEpoch = 0;

  $effect(() => () => {
    destroyed = true;
    focusEpoch += 1;
  });

  $effect(() => {
    const currentHref = listHref;
    const currentDeliveries = deliveriesState;
    untrack(() => {
      const hrefChanged = previousListHref !== null && previousListHref !== currentHref;
      previousListHref = currentHref;
      if (hrefChanged) {
        inspectSubmissions = clearActiveInspectSubmission(inspectSubmissions);
      }
      if (replayState.phase === "confirming") {
        const confirmingId = replayState.deliveryId;
        const stillReplayable =
          !hrefChanged &&
          currentDeliveries.kind === "loaded" &&
          currentDeliveries.deliveries.some(
            (delivery) =>
              delivery.deliveryId === confirmingId && replayDisabledReason(delivery) === null,
          );
        if (!stillReplayable) {
          replayState = IDLE_REPLAY_STATE;
        }
      }
    });
  });

  function hasExternalDialogOpen(): boolean {
    return typeof document !== "undefined" && hasExternalOpenDialog(document, null);
  }

  async function hidePayload(deliveryId: string) {
    assertValidDeliveryId(deliveryId);
    if (destroyed) {
      return;
    }
    dismissedInspection = inspectedDelivery;
    inspectSubmissions = cancelActiveInspectForDelivery(inspectSubmissions, deliveryId);
    const epoch = ++focusEpoch;
    await tick();
    if (
      !destroyed &&
      epoch === focusEpoch &&
      renderedInspectedDeliveryId === null &&
      !hasExternalDialogOpen()
    ) {
      focusInspectTrigger(deliveryId);
    }
  }

  async function openReplayConfirm(deliveryId: string) {
    assertValidDeliveryId(deliveryId);
    if (destroyed) {
      return;
    }
    const next = openReplayConfirmation(replayState, deliveryId);
    if (next === replayState) {
      return;
    }
    replayState = next;
    const epoch = ++focusEpoch;
    await tick();
    if (
      !destroyed &&
      epoch === focusEpoch &&
      replayState.phase === "confirming" &&
      replayState.deliveryId === deliveryId &&
      !hasExternalDialogOpen()
    ) {
      focusReplayCancel(deliveryId);
    }
  }

  async function cancelReplayConfirm(deliveryId: string) {
    assertValidDeliveryId(deliveryId);
    if (destroyed) {
      return;
    }
    const next = cancelReplayConfirmation(replayState, deliveryId);
    if (next === replayState) {
      return;
    }
    replayState = next;
    const epoch = ++focusEpoch;
    await tick();
    if (
      !destroyed &&
      epoch === focusEpoch &&
      replayState.phase === "idle" &&
      !hasExternalDialogOpen()
    ) {
      focusReplayTrigger(deliveryId);
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (!shouldHandleWebhookEscapeKeydown(event, hasExternalDialogOpen())) {
      return;
    }
    const action = resolveEscapeAction(replayState, renderedInspectedDeliveryId);
    if (action === null) {
      return;
    }
    event.preventDefault();
    switch (action.kind) {
      case "cancel-replay":
        void cancelReplayConfirm(action.deliveryId);
        break;
      case "hide-payload":
        void hidePayload(action.deliveryId);
        break;
      default:
        assertNever(action, "webhook escape action");
    }
  }

  function linkedRunId(delivery: WebhookDeliveryView): string | null {
    return delivery.runId ?? delivery.deduplicatedRunId;
  }

  function pageHref(before: string | null): string {
    return webhookPageHref(basePath, { status: selectedStatus, event: selectedEvent, before });
  }

  function hasActiveFilters(): boolean {
    return selectedStatus !== null || selectedEvent !== null;
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-4">
  {#if form?.problem}
    <AlertBanner tone="error" title="Webhook action failed">
      {form.problem}
    </AlertBanner>
  {/if}

  {#if form?.intent === "replay" && form.replayed}
    {@const replayed = form.replayed}
    {@const replayMeta = webhookStatusMeta(replayed.status)}
    {@const replayRunId = linkedRunId(replayed)}
    <AlertBanner tone="ok" title="Webhook replayed">
      <div class="flex flex-wrap items-center gap-2 text-xs">
        <span>
          Replayed
          <code class="max-w-full break-all font-mono text-fg-primary">{form.replayedSourceId}</code
          >
          as
          <code class="max-w-full break-all font-mono text-fg-primary">{replayed.deliveryId}</code>:
        </span>
        <StatusBadge tone={replayMeta.tone} label={replayMeta.label} size="sm" live={false} />
        {#if replayed.reason}
          <span class="text-fg-secondary">{replayed.reason}</span>
        {/if}
        {#if replayRunId}
          <a href={`/runs/${replayRunId}`} class="font-mono text-fg-primary underline">
            View run #{replayRunId}
          </a>
        {/if}
      </div>
    </AlertBanner>
  {/if}

  <SurfaceCard padding="sm">
    <form method="GET" action={basePath} class="flex flex-wrap items-end gap-3">
      <SelectInput
        id="webhook-status-filter"
        name="status"
        label="Outcome"
        size="sm"
        wrapperClass="min-w-44 flex-1"
        value={statusFilter}
      >
        <option value="">All outcomes</option>
        {#each WEBHOOK_STATUS_OPTIONS as option (option.value)}
          <option value={option.value}>{option.label}</option>
        {/each}
      </SelectInput>

      <SelectInput
        id="webhook-event-filter"
        name="event"
        label="Event"
        size="sm"
        wrapperClass="min-w-44 flex-1"
        value={eventFilter}
      >
        <option value="">All events</option>
        {#each eventOptions as eventName (eventName)}
          <option value={eventName}>{eventName}</option>
        {/each}
      </SelectInput>

      <div class="flex items-center gap-2">
        <Button type="submit" variant="primary" size="sm">Apply filters</Button>
        {#if hasActiveFilters()}
          <Button href={basePath} variant="secondary" size="sm">Reset</Button>
        {/if}
      </div>
    </form>
  </SurfaceCard>

  {#if deliveriesState.kind === "error"}
    <AlertBanner tone="error" title="Could not load webhook deliveries">
      {deliveriesState.problem}
    </AlertBanner>
  {:else if deliveriesState.deliveries.length === 0}
    <SurfaceCard padding="lg">
      <div class="text-center">
        <p class="text-sm font-medium text-fg-primary">No webhook deliveries recorded</p>
        <p class="mt-1 text-xs text-fg-secondary">
          {#if hasActiveFilters()}
            Try clearing the status or event filter to see older deliveries.
          {:else if mode === "unmatched"}
            Invalid-signature, malformed, and unregistered-repository deliveries will appear here.
          {:else}
            Recent GitHub webhook deliveries for this project will appear here with payloads
            retained for 7 days.
          {/if}
        </p>
      </div>
    </SurfaceCard>
  {:else}
    <div class="space-y-3">
      {#each deliveriesState.deliveries as delivery (delivery.deliveryId)}
        {@const meta = webhookStatusMeta(delivery.status)}
        {@const runId = linkedRunId(delivery)}
        {@const disabledReason = replayDisabledReason(delivery)}
        {@const inspectBlockedReason = inspectDisabledReason(delivery)}
        {@const sha = shortSha(delivery.headSha)}
        {@const isInspected = visibleInspectedDelivery?.delivery.deliveryId === delivery.deliveryId}
        {@const isInspecting = isDeliveryInspecting(inspectSubmissions, delivery.deliveryId)}
        {@const rowReplayPhase =
          replayState.phase !== "idle" && replayState.deliveryId === delivery.deliveryId
            ? replayState.phase
            : "idle"}
        <SurfaceCard padding="sm">
          <div class="space-y-3">
            <div class="flex flex-wrap items-start justify-between gap-3">
              <div class="min-w-0 flex-1 space-y-1.5">
                <div class="flex flex-wrap items-center gap-2">
                  <StatusBadge tone={meta.tone} label={meta.label} size="sm" live={false} />
                  <span
                    class="rounded border border-border-subtle bg-canvas px-2 py-0.5 font-mono
                           text-xs text-fg-primary"
                  >
                    {delivery.eventName}{#if delivery.action}
                      <span class="text-fg-secondary"> · {delivery.action}</span>
                    {/if}
                  </span>
                  {#if delivery.httpStatus !== null}
                    <span class="font-mono text-xs text-fg-secondary">
                      HTTP {delivery.httpStatus}
                    </span>
                  {/if}
                  {#if delivery.replayedFromDeliveryId}
                    <span
                      class="max-w-full break-all rounded border border-border-strong
                             bg-surface-elevated px-2 py-0.5 font-mono text-xs text-fg-primary"
                    >
                      replayed from {delivery.replayedFromDeliveryId}
                    </span>
                  {/if}
                </div>

                <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-secondary">
                  <span
                    class="inline-flex max-w-full flex-wrap items-center gap-1.5 font-mono
                           text-fg-primary"
                  >
                    <span class="break-all">{delivery.deliveryId}</span>
                    <CopyButton
                      value={delivery.deliveryId}
                      label="Copy ID"
                      ariaLabels={{
                        idle: `Copy ID for delivery ${delivery.deliveryId}`,
                        copied: `Copied delivery ID ${delivery.deliveryId}`,
                        failed: `Copy failed for delivery ID ${delivery.deliveryId}`,
                      }}
                    />
                  </span>
                  <span><Timestamp iso={delivery.receivedAt} /></span>
                  {#if mode === "unmatched" && delivery.githubRepoId}
                    <span class="font-mono">repo #{delivery.githubRepoId}</span>
                  {/if}
                  {#if delivery.refName}
                    <span class="max-w-full break-all font-mono">{delivery.refName}</span>
                  {/if}
                  {#if sha}
                    <span class="font-mono">{sha}</span>
                  {/if}
                  {#if delivery.actor}
                    <span>by <span class="font-mono text-fg-primary">{delivery.actor}</span></span>
                  {/if}
                </div>

                {#if delivery.reason}
                  <p class="break-words text-xs text-fg-secondary">{delivery.reason}</p>
                {/if}
              </div>

              <div class="flex flex-wrap items-center gap-2">
                {#if runId}
                  <Button href={`/runs/${runId}`} variant="secondary" size="sm">
                    Run #{runId}
                  </Button>
                {/if}

                <form
                  method="POST"
                  action="?/inspect"
                  use:enhance={({ cancel }) => {
                    const deliveryId = delivery.deliveryId;
                    if (
                      destroyed ||
                      inspectBlockedReason !== null ||
                      isDeliveryInspecting(inspectSubmissions, deliveryId) ||
                      inspectSubmissions.pendingTokens.size >= INSPECT_SUBMISSIONS_MAX
                    ) {
                      cancel();
                      return;
                    }
                    const started = beginInspectSubmission(inspectSubmissions, deliveryId);
                    inspectSubmissions = started.state;
                    const epoch = ++focusEpoch;
                    return async ({ update }) => {
                      try {
                        if (
                          destroyed ||
                          !isLatestInspectSubmission(inspectSubmissions, started.token)
                        ) {
                          return;
                        }
                        await update({ reset: false });
                        if (
                          destroyed ||
                          !isLatestInspectSubmission(inspectSubmissions, started.token)
                        ) {
                          return;
                        }
                        dismissedInspection = null;
                        await tick();
                        if (
                          !destroyed &&
                          epoch === focusEpoch &&
                          isLatestInspectSubmission(inspectSubmissions, started.token) &&
                          renderedInspectedDeliveryId === deliveryId &&
                          replayState.phase === "idle" &&
                          !hasExternalDialogOpen()
                        ) {
                          focusPayloadPanel(deliveryId);
                        }
                      } finally {
                        inspectSubmissions = finishInspectSubmission(
                          inspectSubmissions,
                          deliveryId,
                          started.token,
                        );
                      }
                    };
                  }}
                >
                  <HiddenInput name="deliveryId" value={delivery.deliveryId} />
                  <Button
                    id={inspectTriggerId(delivery.deliveryId)}
                    type="submit"
                    variant="secondary"
                    size="sm"
                    disabled={inspectBlockedReason !== null || isInspecting}
                    title={inspectBlockedReason ?? "Inspect stored webhook payload"}
                    aria-expanded={isInspected}
                    aria-controls={isInspected ? payloadPanelId(delivery.deliveryId) : undefined}
                    aria-label={isInspecting
                      ? `Loading payload for delivery ${delivery.deliveryId}`
                      : isInspected
                        ? `Refresh payload for delivery ${delivery.deliveryId}`
                        : `Inspect payload for delivery ${delivery.deliveryId}`}
                  >
                    {isInspecting
                      ? "Loading…"
                      : isInspected
                        ? "Refresh payload"
                        : "Inspect payload"}
                  </Button>
                </form>

                {#if rowReplayPhase !== "idle"}
                  <form
                    method="POST"
                    action="?/replay"
                    use:enhance={({ cancel }) => {
                      const deliveryId = delivery.deliveryId;
                      if (destroyed || disabledReason !== null) {
                        cancel();
                        return;
                      }
                      const nextReplayState = beginReplaySubmission(replayState, deliveryId);
                      if (nextReplayState === null) {
                        cancel();
                        return;
                      }
                      replayState = nextReplayState;
                      inspectSubmissions = clearActiveInspectSubmission(inspectSubmissions);
                      const epoch = ++focusEpoch;
                      return async ({ update }) => {
                        try {
                          await update({ reset: false });
                        } finally {
                          replayState = finishReplaySubmission(replayState, deliveryId);
                        }
                        await tick();
                        if (
                          !destroyed &&
                          epoch === focusEpoch &&
                          replayState.phase === "idle" &&
                          !hasExternalDialogOpen()
                        ) {
                          focusReplayTrigger(deliveryId);
                        }
                      };
                    }}
                  >
                    <HiddenInput name="deliveryId" value={delivery.deliveryId} />
                    <Button
                      type="submit"
                      variant="primary"
                      size="sm"
                      disabled={disabledReason !== null || replayState.phase === "submitting"}
                      aria-label={rowReplayPhase === "submitting"
                        ? `Replaying delivery ${delivery.deliveryId}`
                        : `Confirm replay for delivery ${delivery.deliveryId}`}
                    >
                      {rowReplayPhase === "submitting" ? "Replaying…" : "Confirm replay"}
                    </Button>
                  </form>
                  <Button
                    id={replayCancelId(delivery.deliveryId)}
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={replayState.phase === "submitting"}
                    aria-label={`Cancel replay for delivery ${delivery.deliveryId}`}
                    onclick={() => cancelReplayConfirm(delivery.deliveryId)}
                  >
                    Cancel
                  </Button>
                {:else}
                  <Button
                    id={replayTriggerId(delivery.deliveryId)}
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={disabledReason !== null || replayState.phase === "submitting"}
                    title={disabledReason ?? "Replay this webhook delivery"}
                    aria-label={`Replay delivery ${delivery.deliveryId}`}
                    onclick={() => openReplayConfirm(delivery.deliveryId)}
                  >
                    Replay
                  </Button>
                {/if}
              </div>
            </div>

            <div
              class="flex flex-wrap items-center justify-between gap-2 border-t
                     border-border-subtle pt-2 text-xs text-fg-secondary"
            >
              <div class="flex flex-wrap items-center gap-3">
                <span>Payload: {formatPayloadBytes(delivery.payloadBytes)}</span>
                {#if delivery.payloadAvailable && delivery.payloadExpiresAt}
                  <span>Retained until <Timestamp iso={delivery.payloadExpiresAt} /></span>
                {:else if disabledReason}
                  <span>{disabledReason}</span>
                {/if}
              </div>
              {#if delivery.jobId}
                <span class="font-mono">job #{delivery.jobId}</span>
              {/if}
            </div>

            {#if isInspected}
              <div
                id={payloadPanelId(delivery.deliveryId)}
                class="space-y-2 rounded-control border border-border-default bg-canvas p-3"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <span class="font-mono text-xs font-medium text-fg-primary">
                    Raw webhook payload
                  </span>
                  <div class="flex flex-wrap items-center gap-2">
                    {#if inspectedPrettyJson}
                      <CopyButton
                        value={inspectedPrettyJson}
                        label="Copy JSON"
                        ariaLabels={{
                          idle: `Copy JSON payload for delivery ${delivery.deliveryId}`,
                          copied: `Copied JSON payload for delivery ${delivery.deliveryId}`,
                          failed: `Copy failed for JSON payload of delivery ${delivery.deliveryId}`,
                        }}
                      />
                    {/if}
                    <Button
                      id={hidePayloadId(delivery.deliveryId)}
                      type="button"
                      variant="secondary"
                      size="sm"
                      aria-label={`Hide payload for delivery ${delivery.deliveryId}`}
                      onclick={() => hidePayload(delivery.deliveryId)}
                    >
                      Hide payload
                    </Button>
                  </div>
                </div>
                {#if inspectedPrettyJson}
                  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                  <pre
                    id={payloadViewerId(delivery.deliveryId)}
                    tabindex="0"
                    role="region"
                    aria-label={`Raw webhook payload for delivery ${delivery.deliveryId}`}
                    class="max-h-96 overflow-auto rounded border border-border-subtle
                           bg-surface-elevated p-3 font-mono text-xs leading-relaxed
                           text-fg-primary">{inspectedPrettyJson}</pre>
                {:else}
                  <p class="text-xs text-fg-secondary">
                    {disabledReason ?? PAYLOAD_MISSING_REASON}
                  </p>
                {/if}
              </div>
            {/if}
          </div>
        </SurfaceCard>
      {/each}
    </div>
  {/if}

  {#if beforeDeliveryId || olderCursor}
    <nav aria-label="Webhook delivery pages" class="flex items-center justify-between gap-2">
      <div>
        {#if beforeDeliveryId}
          <Button href={pageHref(null)} variant="secondary" size="sm">Newest</Button>
        {/if}
      </div>
      <div>
        {#if olderCursor}
          <Button href={pageHref(olderCursor)} variant="secondary" size="sm">Older</Button>
        {/if}
      </div>
    </nav>
  {/if}
</div>
