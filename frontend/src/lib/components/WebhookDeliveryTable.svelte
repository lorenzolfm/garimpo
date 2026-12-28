<script module lang="ts">
  export type ReplayState =
    | { phase: "idle" }
    | { phase: "confirming"; deliveryId: string }
    | { phase: "submitting"; deliveryId: string };

  export type EscapeAction =
    | { kind: "cancel-replay"; deliveryId: string }
    | { kind: "hide-payload"; deliveryId: string }
    | null;

  export interface InspectSubmissionState {
    readonly pendingCounts: ReadonlyMap<string, number>;
    readonly latestToken: number;
  }

  export interface FocusableElementLike {
    focus(): void;
  }

  export interface ElementLookupLike {
    getElementById(id: string): FocusableElementLike | null;
  }

  export function inspectTriggerId(deliveryId: string): string {
    return `inspect-webhook-${deliveryId}`;
  }

  export function payloadPanelId(deliveryId: string): string {
    return `payload-webhook-${deliveryId}`;
  }

  export function payloadViewerId(deliveryId: string): string {
    return `payload-viewer-webhook-${deliveryId}`;
  }

  export function hidePayloadId(deliveryId: string): string {
    return `hide-payload-webhook-${deliveryId}`;
  }

  export function replayTriggerId(deliveryId: string): string {
    return `replay-webhook-${deliveryId}`;
  }

  export function replayCancelId(deliveryId: string): string {
    return `cancel-replay-webhook-${deliveryId}`;
  }

  export function createInspectSubmissionState(): InspectSubmissionState {
    return { pendingCounts: new Map(), latestToken: 0 };
  }

  export function beginInspectSubmission(
    state: InspectSubmissionState,
    deliveryId: string,
  ): { state: InspectSubmissionState; token: number } {
    const nextPending = new Map(state.pendingCounts);
    nextPending.set(deliveryId, (nextPending.get(deliveryId) ?? 0) + 1);
    const token = state.latestToken + 1;
    return {
      state: { pendingCounts: nextPending, latestToken: token },
      token,
    };
  }

  export function finishInspectSubmission(
    state: InspectSubmissionState,
    deliveryId: string,
  ): InspectSubmissionState {
    const count = state.pendingCounts.get(deliveryId) ?? 0;
    if (count === 0) {
      return state;
    }
    const nextPending = new Map(state.pendingCounts);
    if (count <= 1) {
      nextPending.delete(deliveryId);
    } else {
      nextPending.set(deliveryId, count - 1);
    }
    return { pendingCounts: nextPending, latestToken: state.latestToken };
  }

  export function isDeliveryInspecting(state: InspectSubmissionState, deliveryId: string): boolean {
    return (state.pendingCounts.get(deliveryId) ?? 0) > 0;
  }

  export function isLatestInspectSubmission(state: InspectSubmissionState, token: number): boolean {
    return token > 0 && state.latestToken === token;
  }

  export function resolveEscapeAction(
    replayState: ReplayState,
    visibleInspectedDeliveryId: string | null,
  ): EscapeAction {
    if (replayState.phase === "confirming") {
      return { kind: "cancel-replay", deliveryId: replayState.deliveryId };
    }
    if (visibleInspectedDeliveryId !== null) {
      return { kind: "hide-payload", deliveryId: visibleInspectedDeliveryId };
    }
    return null;
  }

  export function focusPayloadPanel(
    deliveryId: string,
    root: ElementLookupLike = document,
  ): string | null {
    const viewerId = payloadViewerId(deliveryId);
    const viewer = root.getElementById(viewerId);
    if (viewer) {
      viewer.focus();
      return viewerId;
    }
    const hideId = hidePayloadId(deliveryId);
    const hideButton = root.getElementById(hideId);
    if (hideButton) {
      hideButton.focus();
      return hideId;
    }
    return null;
  }

  export function focusInspectTrigger(
    deliveryId: string,
    root: ElementLookupLike = document,
  ): string | null {
    const triggerId = inspectTriggerId(deliveryId);
    const trigger = root.getElementById(triggerId);
    if (trigger) {
      trigger.focus();
      return triggerId;
    }
    return null;
  }
</script>

<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { tick, untrack } from "svelte";
  import {
    AlertBanner,
    Button,
    CopyButton,
    HiddenInput,
    SelectInput,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import {
    WEBHOOK_EVENT_OPTIONS,
    WEBHOOK_STATUS_OPTIONS,
    formatPayloadBytes,
    formatWebhookPayload,
    replayDisabledReason,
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
  let inspectedDelivery = $derived(form?.intent === "inspect" ? (form.inspected ?? null) : null);
  let dismissedInspection = $state.raw<WebhookDeliveryDetailView | null>(null);
  let visibleInspectedDelivery = $derived(
    inspectedDelivery === dismissedInspection ? null : inspectedDelivery,
  );
  let inspectedPrettyJson = $derived(
    visibleInspectedDelivery ? formatWebhookPayload(visibleInspectedDelivery.payloadJson) : null,
  );
  let olderCursor = $derived(
    deliveriesState.kind === "loaded" ? deliveriesState.nextBeforeDeliveryId : null,
  );
  let listHref = $derived(pageHref(beforeDeliveryId));
  let inspectSubmissions = $state.raw<InspectSubmissionState>(createInspectSubmissionState());
  let replayState = $state.raw<ReplayState>({ phase: "idle" });

  $effect(() => {
    void listHref;
    untrack(() => {
      if (replayState.phase === "confirming") {
        replayState = { phase: "idle" };
      }
    });
  });

  async function hidePayload(deliveryId: string) {
    dismissedInspection = inspectedDelivery;
    await tick();
    focusInspectTrigger(deliveryId);
  }

  async function openReplayConfirm(deliveryId: string) {
    replayState = { phase: "confirming", deliveryId };
    await tick();
    document.getElementById(replayCancelId(deliveryId))?.focus();
  }

  async function cancelReplayConfirm(deliveryId: string) {
    replayState = { phase: "idle" };
    await tick();
    document.getElementById(replayTriggerId(deliveryId))?.focus();
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.key !== "Escape") {
      return;
    }
    const action = resolveEscapeAction(
      replayState,
      visibleInspectedDelivery?.delivery.deliveryId ?? null,
    );
    if (action === null) {
      return;
    }
    event.preventDefault();
    if (action.kind === "cancel-replay") {
      void cancelReplayConfirm(action.deliveryId);
    } else {
      void hidePayload(action.deliveryId);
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
          Replayed <code class="font-mono text-fg-primary">{form.replayedSourceId}</code> as
          <code class="font-mono text-fg-primary">{replayed.deliveryId}</code>:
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
      <div class="min-w-44 flex-1 space-y-1">
        <label for="webhook-status-filter" class="block text-xs font-medium text-fg-secondary">
          Outcome
        </label>
        <SelectInput id="webhook-status-filter" name="status" size="sm" value={statusFilter}>
          <option value="">All outcomes</option>
          {#each WEBHOOK_STATUS_OPTIONS as option (option.value)}
            <option value={option.value}>{option.label}</option>
          {/each}
        </SelectInput>
      </div>

      <div class="min-w-44 flex-1 space-y-1">
        <label for="webhook-event-filter" class="block text-xs font-medium text-fg-secondary">
          Event
        </label>
        <SelectInput id="webhook-event-filter" name="event" size="sm" value={eventFilter}>
          <option value="">All events</option>
          {#each WEBHOOK_EVENT_OPTIONS as eventName (eventName)}
            <option value={eventName}>{eventName}</option>
          {/each}
        </SelectInput>
      </div>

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
                      class="rounded border border-border-strong bg-surface-elevated px-2 py-0.5
                             font-mono text-xs text-fg-primary"
                    >
                      replayed from {delivery.replayedFromDeliveryId}
                    </span>
                  {/if}
                </div>

                <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-secondary">
                  <span class="inline-flex items-center gap-1.5 font-mono text-fg-primary">
                    <span>{delivery.deliveryId}</span>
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
                    <span class="font-mono">{delivery.refName}</span>
                  {/if}
                  {#if sha}
                    <span class="font-mono">{sha}</span>
                  {/if}
                  {#if delivery.actor}
                    <span>by <span class="font-mono text-fg-primary">{delivery.actor}</span></span>
                  {/if}
                </div>

                {#if delivery.reason}
                  <p class="text-xs text-fg-secondary">{delivery.reason}</p>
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
                  use:enhance={() => {
                    const deliveryId = delivery.deliveryId;
                    const started = beginInspectSubmission(inspectSubmissions, deliveryId);
                    inspectSubmissions = started.state;
                    return async ({ update }) => {
                      try {
                        await update({ reset: false });
                        await tick();
                        if (
                          isLatestInspectSubmission(inspectSubmissions, started.token) &&
                          visibleInspectedDelivery?.delivery.deliveryId === deliveryId
                        ) {
                          focusPayloadPanel(deliveryId);
                        }
                      } finally {
                        inspectSubmissions = finishInspectSubmission(
                          inspectSubmissions,
                          deliveryId,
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
                    disabled={isInspecting}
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
                    use:enhance={() => {
                      replayState = { phase: "submitting", deliveryId: delivery.deliveryId };
                      return async ({ update }) => {
                        try {
                          await update({ reset: false });
                        } finally {
                          replayState = { phase: "idle" };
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
                    {disabledReason ?? "No raw payload is stored for this delivery."}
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
