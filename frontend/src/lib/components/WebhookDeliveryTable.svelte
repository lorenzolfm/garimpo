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

  type ReplayState =
    | { phase: "idle" }
    | { phase: "confirming"; deliveryId: string }
    | { phase: "submitting"; deliveryId: string };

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
  let inspectingDeliveryId = $state<string | null>(null);
  let replayState = $state.raw<ReplayState>({ phase: "idle" });

  $effect(() => {
    void listHref;
    untrack(() => {
      if (replayState.phase === "confirming") {
        replayState = { phase: "idle" };
      }
    });
  });

  function inspectTriggerId(deliveryId: string): string {
    return `inspect-webhook-${deliveryId}`;
  }

  function replayTriggerId(deliveryId: string): string {
    return `replay-webhook-${deliveryId}`;
  }

  function replayCancelId(deliveryId: string): string {
    return `cancel-replay-webhook-${deliveryId}`;
  }

  async function hidePayload(deliveryId: string) {
    dismissedInspection = inspectedDelivery;
    await tick();
    document.getElementById(inspectTriggerId(deliveryId))?.focus();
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
    if (replayState.phase === "confirming") {
      event.preventDefault();
      void cancelReplayConfirm(replayState.deliveryId);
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
        {@const isInspecting = inspectingDeliveryId === delivery.deliveryId}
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
                    inspectingDeliveryId = delivery.deliveryId;
                    return async ({ update }) => {
                      try {
                        await update({ reset: false });
                      } finally {
                        if (inspectingDeliveryId === delivery.deliveryId) {
                          inspectingDeliveryId = null;
                        }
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
              <div class="space-y-2 rounded-control border border-border-default bg-canvas p-3">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <span class="font-mono text-xs font-medium text-fg-primary">
                    Raw webhook payload
                  </span>
                  <div class="flex flex-wrap items-center gap-2">
                    {#if inspectedPrettyJson}
                      <CopyButton value={inspectedPrettyJson} label="Copy JSON" />
                    {/if}
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      onclick={() => hidePayload(delivery.deliveryId)}
                    >
                      Hide payload
                    </Button>
                  </div>
                </div>
                {#if inspectedPrettyJson}
                  <pre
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
