<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import {
    PAIRING_TTL_DEFAULT,
    formatExpiryCountdown,
    formatMib,
    formatRelativeTime,
    workerStatusDot,
    workerStatusTone,
    type PairingTokenView,
    type WorkerView,
  } from "$lib/machines";
  import { formatTime } from "$lib/runs";
  import type { ActionData, PageData } from "./$types";

  const REFRESH_MS = 5_000;
  const COPY_FEEDBACK_MS = 1_500;

  let { data, form = null }: { data: PageData; form?: ActionData } = $props();

  let pairingPanelOpen = $state(false);
  let pairingDismissed = $state(false);
  let pairingToken = $state<PairingTokenView | null>(null);
  let pairingPending = $state(false);
  let pairMachineName = $state("");
  let pairLabels = $state("");
  let pairTtl = $state(PAIRING_TTL_DEFAULT);
  let copiedToken = $state(false);

  let editingWorkerId = $state<string | null>(null);
  let editSlots = $state("");
  let editLabels = $state("");
  let confirmingRevokeId = $state<string | null>(null);
  let pendingWorkerKey = $state<string | null>(null);
  let dismissedRowError = $state(false);

  const activePairingToken = $derived.by<PairingTokenView | null>(() => {
    if (pairingToken !== null) {
      return pairingToken;
    }
    if (!pairingDismissed && form?.action === "pair" && form.ok) {
      return form.pairing;
    }
    return null;
  });

  const isPairingPanelVisible = $derived(
    pairingPanelOpen || activePairingToken !== null || (form?.action === "pair" && !form.ok),
  );

  const pairError = $derived(form?.action === "pair" && !form.ok ? form.problem : null);

  const rowError = $derived.by<string | null>(() => {
    if (dismissedRowError || !form || form.ok) {
      return null;
    }
    if (form.action === "togglePause" || form.action === "drain" || form.action === "revoke") {
      return form.problem;
    }
    if (form.action === "update" && form.workerId !== editingWorkerId) {
      return form.problem;
    }
    return null;
  });

  const activeEditErrors = $derived.by<{
    problem: string | null;
    maxConcurrency?: string;
    labels?: string;
  }>(() => {
    if (form?.action === "update" && !form.ok && form.workerId === editingWorkerId) {
      return {
        problem: form.problem,
        maxConcurrency: form.fieldErrors?.maxConcurrency,
        labels: form.fieldErrors?.labels,
      };
    }
    return { problem: null };
  });

  const isPollingPaused = $derived(
    editingWorkerId !== null || confirmingRevokeId !== null || pendingWorkerKey !== null,
  );

  $effect(() => {
    if (isPollingPaused) {
      return;
    }
    const timer = setInterval(() => {
      void invalidate("garimpo:machines");
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });

  function togglePairingPanel() {
    pairingPanelOpen = !isPairingPanelVisible;
  }

  function dismissPairingToken() {
    pairingToken = null;
    pairingDismissed = true;
    copiedToken = false;
  }

  async function copyTokenToClipboard(token: string) {
    try {
      await navigator.clipboard.writeText(token);
      copiedToken = true;
      setTimeout(() => {
        copiedToken = false;
      }, COPY_FEEDBACK_MS);
    } catch {
      copiedToken = false;
    }
  }

  function startEdit(worker: WorkerView) {
    if (editingWorkerId === worker.id) {
      cancelEdit();
      return;
    }
    confirmingRevokeId = null;
    editingWorkerId = worker.id;
    editSlots = String(worker.maxConcurrency);
    editLabels = worker.labels.join(", ");
  }

  function cancelEdit() {
    editingWorkerId = null;
    editSlots = "";
    editLabels = "";
  }

  function startRevoke(workerId: string) {
    editingWorkerId = null;
    confirmingRevokeId = workerId;
    dismissedRowError = false;
  }

  function cancelRevoke() {
    confirmingRevokeId = null;
  }

  function isWorkerBusy(workerId: string): boolean {
    return pendingWorkerKey !== null && pendingWorkerKey.startsWith(`${workerId}:`);
  }

  const inputClass =
    "w-full rounded-control border border-border-default bg-canvas px-3 py-2 font-mono text-xs " +
    "text-fg-primary placeholder:text-fg-muted focus:border-accent focus:outline-none";

  const rowButtonClass =
    "rounded border border-border-default px-2 py-1 font-mono text-[11px] text-fg-secondary " +
    "transition-colors hover:border-border-strong hover:bg-surface-elevated hover:text-fg-primary " +
    "disabled:cursor-not-allowed disabled:opacity-50";
</script>

<section class="space-y-6">
  <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight text-fg-primary">Machines</h1>
      <p class="mt-1 text-sm text-fg-secondary">
        Manage enrolled build workers and mint one-time pairing tokens.
      </p>
    </div>
    <div>
      <button
        type="button"
        id="toggle-pairing-btn"
        aria-expanded={isPairingPanelVisible}
        aria-controls="pairing-panel"
        onclick={togglePairingPanel}
        class="rounded-control bg-accent px-4 py-2 font-mono text-xs font-semibold text-canvas
               transition-colors hover:bg-accent-hover"
      >
        {isPairingPanelVisible ? "Hide pairing panel" : "Pair machine"}
      </button>
    </div>
  </div>

  {#if isPairingPanelVisible}
    <section
      id="pairing-panel"
      aria-label="Create pairing token"
      class="space-y-4 rounded-xl border border-border-default bg-surface p-4"
    >
      <div class="flex items-center justify-between">
        <h2 class="text-sm font-semibold text-fg-primary">Create pairing token</h2>
      </div>

      <form
        method="POST"
        action="?/pair"
        class="grid grid-cols-1 items-end gap-3 md:grid-cols-12"
        use:enhance={() => {
          pairingPending = true;
          pairingDismissed = false;
          return async ({ result, update }) => {
            await update({ reset: false });
            pairingPending = false;
            if (result.type === "success") {
              const payload = result.data as
                { action: "pair"; ok: true; pairing: PairingTokenView } | undefined;
              if (payload?.ok && payload.pairing) {
                pairingToken = payload.pairing;
                pairingPanelOpen = true;
                pairMachineName = "";
                pairLabels = "";
                pairTtl = PAIRING_TTL_DEFAULT;
              }
            }
          };
        }}
      >
        <div class="space-y-1.5 md:col-span-4">
          <label
            for="machine-name"
            class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
          >
            Machine name
          </label>
          <input
            id="machine-name"
            name="machineName"
            type="text"
            required
            placeholder="homelab-3"
            bind:value={pairMachineName}
            class={inputClass}
          />
        </div>

        <div class="space-y-1.5 md:col-span-4">
          <label
            for="machine-labels"
            class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
          >
            Labels
          </label>
          <input
            id="machine-labels"
            name="labels"
            type="text"
            placeholder="homelab, nix"
            bind:value={pairLabels}
            class={inputClass}
          />
        </div>

        <div class="space-y-1.5 md:col-span-2">
          <label
            for="token-ttl"
            class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
          >
            TTL
          </label>
          <select id="token-ttl" name="ttl" bind:value={pairTtl} class={inputClass}>
            <option value="15m">15m</option>
            <option value="1h">1h</option>
            <option value="24h">24h</option>
          </select>
        </div>

        <div class="md:col-span-2">
          <button
            type="submit"
            disabled={pairingPending}
            class="w-full rounded-control bg-accent px-4 py-2 font-mono text-xs font-semibold
                   text-canvas transition-colors hover:bg-accent-hover disabled:cursor-not-allowed
                   disabled:opacity-50"
          >
            {pairingPending ? "Creating…" : "Create token"}
          </button>
        </div>
      </form>

      {#if pairError}
        <p
          role="alert"
          class="rounded-control border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs
                 text-rose-300"
        >
          {pairError}
        </p>
      {/if}

      {#if activePairingToken}
        <div
          role="status"
          class="flex flex-col justify-between gap-3 rounded-lg border border-emerald-500/30
                 bg-emerald-500/10 px-4 py-3 md:flex-row md:items-center"
        >
          <div class="flex flex-wrap items-center gap-3">
            <span class="inline-block h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-400"></span>
            <code class="break-all font-mono text-xs font-medium text-emerald-300">
              {activePairingToken.token}
            </code>
            {#if activePairingToken.expiresAt}
              <span
                class="font-mono text-[11px] text-fg-secondary"
                title={formatTime(activePairingToken.expiresAt)}
              >
                {formatExpiryCountdown(activePairingToken.expiresAt)}
              </span>
            {/if}
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <code
              class="rounded border border-border-default bg-canvas px-2 py-1 font-mono text-[11px]
                     text-fg-secondary"
            >
              garimpo-worker --token-file
            </code>
            <button
              type="button"
              id="copy-token-btn"
              onclick={() => void copyTokenToClipboard(activePairingToken.token)}
              class="rounded-control border border-border-default bg-surface-elevated px-3 py-1.5
                     font-mono text-xs text-fg-primary transition-colors hover:border-border-strong"
            >
              {copiedToken ? "Copied" : "Copy token"}
            </button>
            <button
              type="button"
              onclick={dismissPairingToken}
              class="rounded-control border border-border-default px-2.5 py-1.5 font-mono text-xs
                     text-fg-secondary transition-colors hover:border-border-strong
                     hover:text-fg-primary"
            >
              Dismiss
            </button>
          </div>
        </div>
      {/if}
    </section>
  {/if}

  {#if rowError}
    <div
      role="alert"
      class="flex items-center justify-between gap-3 rounded-lg border border-rose-500/40
             bg-rose-500/10 px-3.5 py-2.5 text-sm text-rose-300"
    >
      <span>{rowError}</span>
      <button
        type="button"
        onclick={() => {
          dismissedRowError = true;
        }}
        class="font-mono text-xs text-rose-200 underline-offset-2 hover:underline"
      >
        Dismiss
      </button>
    </div>
  {/if}

  {#if data.problem}
    <p
      role="alert"
      class="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-300"
    >
      Could not list machines: {data.problem}
    </p>
  {:else if data.workers.length === 0}
    <p class="text-sm text-fg-secondary">
      No machines enrolled yet. Use <strong class="font-medium text-fg-primary">Pair machine</strong
      >
      above or create a pairing token with
      <code class="font-mono text-fg-primary">garimpo admin pairing-token create</code>
      and pass it to <code class="font-mono text-fg-primary">garimpo-worker</code> via
      <code class="font-mono text-fg-primary">--token-file</code>.
    </p>
  {:else}
    <div class="overflow-hidden rounded-xl border border-border-default bg-surface">
      <div class="overflow-x-auto">
        <table class="w-full border-collapse text-left text-sm">
          <thead>
            <tr
              class="border-b border-border-default bg-canvas font-mono text-[11px] uppercase
                     tracking-wider text-fg-secondary"
            >
              <th class="whitespace-nowrap px-3 py-3">Machine</th>
              <th class="whitespace-nowrap px-3 py-3">Status</th>
              <th class="whitespace-nowrap px-3 py-3">Hardware</th>
              <th class="whitespace-nowrap px-3 py-3">Slots</th>
              <th class="whitespace-nowrap px-3 py-3">Labels</th>
              <th class="whitespace-nowrap px-3 py-3">Heartbeat</th>
              <th class="whitespace-nowrap px-3 py-3 text-right">Actions</th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border-subtle">
            {#each data.workers as worker (worker.id)}
              {@const isEditing = editingWorkerId === worker.id}
              {@const isConfirmingRevoke = confirmingRevokeId === worker.id}
              {@const busy = isWorkerBusy(worker.id)}
              {@const isRevoked = worker.status === "revoked"}
              <tr
                class={[
                  "transition-colors hover:bg-surface-elevated/60",
                  isEditing && "bg-surface-elevated/40",
                ]}
              >
                <td class="whitespace-nowrap px-3 py-3">
                  <div
                    class={[
                      "font-mono text-xs font-medium",
                      isRevoked ? "text-fg-secondary" : "text-fg-primary",
                    ]}
                  >
                    {worker.name}
                  </div>
                  <div class="font-mono text-[11px] text-fg-muted">
                    {worker.os}/{worker.arch}
                  </div>
                </td>

                <td class="whitespace-nowrap px-3 py-3">
                  <div class="inline-flex flex-nowrap items-center gap-1.5">
                    <span
                      class={`inline-flex items-center gap-1.5 rounded-control border px-2 py-0.5
                              font-mono text-[11px] ${workerStatusTone(worker.status)}`}
                    >
                      <span
                        aria-hidden="true"
                        class={`h-1.5 w-1.5 rounded-full ${workerStatusDot(worker.status)}`}
                      ></span>
                      {worker.status}
                    </span>
                    {#if worker.paused}
                      <span
                        class="inline-flex items-center gap-1.5 rounded-control border
                               border-border-default bg-surface-elevated px-2 py-0.5 font-mono
                               text-[11px] text-fg-secondary"
                      >
                        <span aria-hidden="true" class="h-1.5 w-1.5 rounded-full bg-fg-muted"
                        ></span>
                        paused
                      </span>
                    {/if}
                  </div>
                </td>

                <td class="whitespace-nowrap px-3 py-3 font-mono text-xs text-fg-secondary">
                  <div>
                    {worker.cpuCores}c · {formatMib(worker.memoryMib)} ·
                    {formatMib(worker.diskFreeMib)} free
                  </div>
                  {#if worker.capabilities.length > 0}
                    <div class="text-[11px] text-fg-muted">
                      {worker.capabilities.join(", ")}
                    </div>
                  {/if}
                </td>

                <td
                  class={[
                    "whitespace-nowrap px-3 py-3 font-mono text-xs",
                    isRevoked ? "text-fg-secondary" : "text-fg-primary",
                  ]}
                >
                  {worker.maxConcurrency}
                </td>

                <td class="whitespace-nowrap px-3 py-3 font-mono text-xs text-fg-secondary">
                  {worker.labels.length > 0 ? worker.labels.join(", ") : "—"}
                </td>

                <td
                  class="whitespace-nowrap px-3 py-3 font-mono text-xs text-fg-secondary"
                  title={formatTime(worker.lastHeartbeatAt)}
                >
                  {formatRelativeTime(worker.lastHeartbeatAt)}
                </td>

                <td class="whitespace-nowrap px-3 py-3 text-right">
                  {#if isRevoked}
                    <span class="font-mono text-[11px] text-fg-muted">Revoked</span>
                  {:else if isConfirmingRevoke}
                    <div class="inline-flex items-center gap-1.5">
                      <span class="font-mono text-[11px] text-rose-300">
                        Revoke {worker.name}?
                      </span>
                      <form
                        method="POST"
                        action="?/revoke"
                        class="inline"
                        use:enhance={() => {
                          pendingWorkerKey = `${worker.id}:revoke`;
                          dismissedRowError = false;
                          return async ({ result, update }) => {
                            await update({ reset: false });
                            pendingWorkerKey = null;
                            if (result.type === "success") {
                              confirmingRevokeId = null;
                            }
                          };
                        }}
                      >
                        <input type="hidden" name="workerId" value={worker.id} />
                        <button
                          type="submit"
                          disabled={busy}
                          class="rounded border border-rose-500/50 bg-rose-500/20 px-2 py-1
                                 font-mono text-[11px] font-medium text-rose-200 transition-colors
                                 hover:bg-rose-500/30 disabled:cursor-not-allowed
                                 disabled:opacity-50"
                        >
                          {pendingWorkerKey === `${worker.id}:revoke`
                            ? "Revoking…"
                            : "Confirm revoke"}
                        </button>
                      </form>
                      <button
                        type="button"
                        disabled={busy}
                        onclick={cancelRevoke}
                        class={rowButtonClass}
                      >
                        Cancel
                      </button>
                    </div>
                  {:else}
                    <div class="inline-flex items-center gap-1.5">
                      <form
                        method="POST"
                        action="?/togglePause"
                        class="inline"
                        use:enhance={() => {
                          pendingWorkerKey = `${worker.id}:pause`;
                          dismissedRowError = false;
                          return async ({ update }) => {
                            await update({ reset: false });
                            pendingWorkerKey = null;
                          };
                        }}
                      >
                        <input type="hidden" name="workerId" value={worker.id} />
                        <input
                          type="hidden"
                          name="paused"
                          value={worker.paused ? "false" : "true"}
                        />
                        <button type="submit" disabled={busy} class={rowButtonClass}>
                          {#if pendingWorkerKey === `${worker.id}:pause`}
                            {worker.paused ? "Resuming…" : "Pausing…"}
                          {:else}
                            {worker.paused ? "Resume" : "Pause"}
                          {/if}
                        </button>
                      </form>

                      {#if worker.status !== "draining"}
                        <form
                          method="POST"
                          action="?/drain"
                          class="inline"
                          use:enhance={() => {
                            pendingWorkerKey = `${worker.id}:drain`;
                            dismissedRowError = false;
                            return async ({ update }) => {
                              await update({ reset: false });
                              pendingWorkerKey = null;
                            };
                          }}
                        >
                          <input type="hidden" name="workerId" value={worker.id} />
                          <button type="submit" disabled={busy} class={rowButtonClass}>
                            {pendingWorkerKey === `${worker.id}:drain` ? "Draining…" : "Drain"}
                          </button>
                        </form>
                      {/if}

                      <button
                        type="button"
                        disabled={busy}
                        aria-expanded={isEditing}
                        onclick={() => startEdit(worker)}
                        class={isEditing
                          ? "rounded border border-accent/50 bg-accent/10 px-2 py-1 font-mono " +
                            "text-[11px] text-accent transition-colors disabled:cursor-not-allowed " +
                            "disabled:opacity-50"
                          : rowButtonClass}
                      >
                        Edit
                      </button>

                      <button
                        type="button"
                        disabled={busy}
                        onclick={() => startRevoke(worker.id)}
                        class="rounded border border-rose-500/30 px-2 py-1 font-mono text-[11px]
                               text-rose-300 transition-colors hover:bg-rose-500/10
                               disabled:cursor-not-allowed disabled:opacity-50"
                      >
                        Revoke
                      </button>
                    </div>
                  {/if}
                </td>
              </tr>

              {#if isEditing}
                <tr class="bg-surface-elevated" id={`edit-row-${worker.id}`}>
                  <td colspan="7" class="px-4 py-3">
                    <form
                      method="POST"
                      action="?/update"
                      class="space-y-2.5"
                      use:enhance={() => {
                        pendingWorkerKey = `${worker.id}:update`;
                        dismissedRowError = false;
                        return async ({ result, update }) => {
                          await update({ reset: false });
                          pendingWorkerKey = null;
                          if (result.type === "success") {
                            cancelEdit();
                          }
                        };
                      }}
                    >
                      <input type="hidden" name="workerId" value={worker.id} />
                      <div class="flex flex-wrap items-center justify-between gap-4">
                        <div class="flex flex-wrap items-center gap-4">
                          <div class="flex items-center gap-2">
                            <label
                              for={`edit-slots-${worker.id}`}
                              class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
                            >
                              Slots
                            </label>
                            <input
                              id={`edit-slots-${worker.id}`}
                              name="maxConcurrency"
                              type="text"
                              inputmode="numeric"
                              required
                              bind:value={editSlots}
                              aria-invalid={activeEditErrors.maxConcurrency ? "true" : undefined}
                              class="w-20 rounded-control border border-border-default bg-canvas
                                     px-2.5 py-1 font-mono text-xs text-fg-primary
                                     focus:border-accent focus:outline-none"
                            />
                          </div>
                          <div class="flex items-center gap-2">
                            <label
                              for={`edit-labels-${worker.id}`}
                              class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
                            >
                              Labels
                            </label>
                            <input
                              id={`edit-labels-${worker.id}`}
                              name="labels"
                              type="text"
                              placeholder="homelab, nix"
                              bind:value={editLabels}
                              aria-invalid={activeEditErrors.labels ? "true" : undefined}
                              class="w-64 rounded-control border border-border-default bg-canvas
                                     px-2.5 py-1 font-mono text-xs text-fg-primary
                                     placeholder:text-fg-muted focus:border-accent
                                     focus:outline-none"
                            />
                          </div>
                        </div>

                        <div class="flex items-center gap-2">
                          <button
                            type="submit"
                            disabled={busy}
                            class="rounded-control bg-accent px-3 py-1 font-mono text-xs
                                   font-semibold text-canvas transition-colors hover:bg-accent-hover
                                   disabled:cursor-not-allowed disabled:opacity-50"
                          >
                            {pendingWorkerKey === `${worker.id}:update` ? "Saving…" : "Save"}
                          </button>
                          <button
                            type="button"
                            disabled={busy}
                            onclick={cancelEdit}
                            class="rounded-control border border-border-default bg-surface px-3 py-1
                                   font-mono text-xs text-fg-secondary transition-colors
                                   hover:border-border-strong hover:text-fg-primary
                                   disabled:cursor-not-allowed disabled:opacity-50"
                          >
                            Cancel
                          </button>
                        </div>
                      </div>

                      {#if activeEditErrors.maxConcurrency || activeEditErrors.labels || activeEditErrors.problem}
                        <div role="alert" class="space-y-1 text-xs text-rose-300">
                          {#if activeEditErrors.maxConcurrency}
                            <p>{activeEditErrors.maxConcurrency}</p>
                          {/if}
                          {#if activeEditErrors.labels}
                            <p>{activeEditErrors.labels}</p>
                          {/if}
                          {#if !activeEditErrors.maxConcurrency && !activeEditErrors.labels && activeEditErrors.problem}
                            <p>{activeEditErrors.problem}</p>
                          {/if}
                        </div>
                      {/if}
                    </form>
                  </td>
                </tr>
              {/if}
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  {/if}
</section>
