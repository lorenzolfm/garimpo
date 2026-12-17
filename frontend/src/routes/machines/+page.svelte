<script lang="ts">
  import { untrack, tick } from "svelte";
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import {
    AlertBanner,
    Button,
    CopyButton,
    DataTable,
    LiveRefreshControl,
    PageHeader,
    Select,
    StatusBadge,
    SurfaceCard,
    TextInput,
    type DataTableColumns,
  } from "$lib/components/ui";
  import { workerArchLabel, workerOsLabel } from "$lib/labels";
  import {
    DEFAULT_WORKER_SERVER_URL,
    PAIRING_TTL_DEFAULT,
    LABELS_INPUT_MAX,
    WORKER_NAME_SIZE_MAX,
    WORKER_SETUP_PLATFORMS,
    WORKER_SETUP_PLATFORM_SPECS,
    buildWorkerSetupSnippets,
    formatExpiryCountdown,
    formatMib,
    formatRelativeTime,
    nextWorkerSetupPlatform,
    parseWorkerServerUrl,
    workerStatusTone,
    type PairingTokenView,
    type WorkerSetupPlatform,
    type WorkerView,
  } from "$lib/machines";
  import { createCopyController, INITIAL_COPY_FEEDBACK, type CopyFeedback } from "$lib/projects";
  import { formatTime } from "$lib/runs";
  import type { ActionData, PageData, SubmitFunction } from "./$types";

  const REFRESH_MS = 5_000;

  const machineColumns: DataTableColumns = [
    { label: "Machine", class: "whitespace-nowrap" },
    { label: "Status", class: "whitespace-nowrap" },
    { label: "Hardware", class: "whitespace-nowrap" },
    { label: "Slots", class: "whitespace-nowrap" },
    { label: "Labels", class: "whitespace-nowrap" },
    { label: "Heartbeat", class: "whitespace-nowrap" },
    { label: "Actions", align: "right", class: "whitespace-nowrap" },
  ];

  let { data, form = null }: { data: PageData; form?: ActionData } = $props();

  let paused = $state(false);
  let refreshing = false;

  type Failure = Extract<NonNullable<ActionData>, { ok: false }>;
  type Row =
    | {
        kind: "edit";
        id: string;
        slots: string;
        labels: string;
        originalSlots: string;
        originalLabels: string;
      }
    | { kind: "revoke"; id: string };

  function editRow(worker: WorkerView): Extract<Row, { kind: "edit" }> {
    const slots = String(worker.maxConcurrency);
    const labels = worker.labels.join(", ");
    return {
      kind: "edit",
      id: worker.id,
      slots,
      labels,
      originalSlots: slots,
      originalLabels: labels,
    };
  }

  function initialRow(): Row | null {
    const failed = form?.action === "update" && !form.ok ? form : null;
    const revokeId = form?.action === "revoke" && !form.ok ? form.workerId : data.controls?.revoke;
    const id = failed?.workerId ?? data.controls?.edit ?? revokeId;
    const worker = data.workers.find((item) => item.id === id && canManage(item));
    if (!worker) return null;
    if (failed) {
      return {
        ...editRow(worker),
        slots: failed.values.maxConcurrency,
        labels: failed.values.labels,
        originalSlots: failed.values.originalSlots,
        originalLabels: failed.values.originalLabels,
      };
    }
    return data.controls?.edit ? editRow(worker) : { kind: "revoke", id: worker.id };
  }

  function canManage(worker: WorkerView) {
    return (
      worker.status === "online" || worker.status === "offline" || worker.status === "draining"
    );
  }

  let row = $state<Row | null>(untrack(initialRow));
  let failure = $state<Failure | null>(untrack(() => (form && !form.ok ? form : null)));
  let pairingPanelOpen = $state(untrack(() => form?.action === "pair" || !!data.controls?.pair));
  let pairingToken = $state<PairingTokenView | null>(
    untrack(() => (form?.action === "pair" && form.ok ? form.pairing : null)),
  );
  let pairMachineName = $state(
    untrack(() => (failure?.action === "pair" ? failure.values.machineName : "")),
  );
  let pairLabels = $state(untrack(() => (failure?.action === "pair" ? failure.values.labels : "")));
  let pairTtl = $state(
    untrack(() => (failure?.action === "pair" ? failure.values.ttl : PAIRING_TTL_DEFAULT)),
  );
  type Pending =
    | { action: "pair" }
    | {
        action: Exclude<NonNullable<ActionData>["action"], "pair">;
        id: string;
      };
  let pending = $state<Pending | null>(null);
  let now = $state<Date | null>(null);
  let setupPlatform = $state<WorkerSetupPlatform>("cli");
  const workerServerUrl = $derived.by(() => {
    const parsed =
      data.workerServerUrl === undefined ? null : parseWorkerServerUrl(data.workerServerUrl);
    return parsed?.ok ? parsed.value : DEFAULT_WORKER_SERVER_URL;
  });

  function handleSetupTabKeydown(event: KeyboardEvent, current: WorkerSetupPlatform) {
    const next = nextWorkerSetupPlatform(current, event.key);
    if (next === null) {
      return;
    }
    event.preventDefault();
    setupPlatform = next;
    if (typeof document !== "undefined") {
      document.getElementById(`setup-tab-${next}`)?.focus();
    }
  }
  let copyFeedback = $state<CopyFeedback>(INITIAL_COPY_FEEDBACK);
  const copy = createCopyController({
    flushTick: tick,
    onChange: (next) => {
      copyFeedback = next;
    },
  });
  $effect(() => () => copy.dispose());
  const copyLabel = $derived(
    copyFeedback.kind !== "idle" && copyFeedback.repository === pairingToken?.tokenId
      ? copyFeedback.kind === "copied"
        ? "Copied"
        : "Copy failed — select the token to copy it"
      : "Copy token",
  );

  const activeRow = $derived(
    row && data.workers.some((w) => w.id === row?.id && canManage(w)) ? row : null,
  );
  const activeEditErrors = $derived(
    failure?.action === "update" && activeRow?.kind === "edit" && failure.workerId === activeRow.id
      ? failure
      : null,
  );
  const rowError = $derived(
    failure && failure.action !== "pair" && !activeEditErrors ? failure.problem : null,
  );
  const controlsActive = $derived(activeRow !== null || pending !== null);

  function selectControl(event: SubmitEvent) {
    event.preventDefault();
    const button = event.submitter;
    if (pending !== null || !(button instanceof HTMLButtonElement)) return;
    switch (button.name) {
      case "pair":
        pairingPanelOpen = true;
        break;
      case "hide":
        pairingPanelOpen = false;
        break;
      case "dismiss":
        pairingToken = null;
        break;
      case "edit":
      case "revoke": {
        const worker = data.workers.find((item) => item.id === button.value && canManage(item));
        if (!worker) return;
        row = button.name === "edit" ? editRow(worker) : { kind: "revoke", id: worker.id };
        failure = null;
        break;
      }
      case "cancel":
        row = null;
        failure = null;
        break;
    }
  }

  function submit(operation: Pending): SubmitFunction {
    const { action } = operation;
    return ({ cancel }) => {
      if (pending) {
        cancel();
        return;
      }
      pending = operation;
      failure = null;
      if (action === "pair") pairingToken = null;
      return async ({ result, update }) => {
        try {
          if (result.type === "success" && result.data) {
            if (result.data.action === "pair") {
              pairingToken = result.data.pairing;
              pairMachineName = "";
              pairLabels = "";
              pairTtl = PAIRING_TTL_DEFAULT;
            } else {
              if (action === "update" || action === "revoke") row = null;
              await invalidate("garimpo:machines");
            }
          } else if (result.type === "failure" && result.data) {
            failure = result.data;
            if (action !== "pair" && (result.status === 404 || result.status === 412)) {
              await invalidate("garimpo:machines");
            }
          } else {
            await update();
          }
        } finally {
          pending = null;
        }
      };
    };
  }

  async function refresh() {
    if (refreshing) {
      return;
    }
    refreshing = true;
    try {
      await invalidate("garimpo:machines");
    } catch (caught) {
      console.error("Refreshing machines failed:", caught);
    } finally {
      refreshing = false;
    }
  }

  function togglePause() {
    paused = !paused;
    if (!paused) {
      void refresh();
    }
  }

  $effect(() => {
    if (paused || controlsActive) {
      return;
    }
    const timer = setInterval(() => {
      void refresh();
    }, REFRESH_MS);
    return () => clearInterval(timer);
  });

  $effect(() => {
    if (!pairingPanelOpen || !pairingToken) return;
    now = new Date();
    const timer = setInterval(() => {
      now = new Date();
    }, 1_000);
    return () => clearInterval(timer);
  });

  const activeTabClass =
    "rounded-control border border-accent/50 bg-accent/10 px-2.5 py-1 font-mono text-[11px] " +
    "font-medium text-accent transition-colors";

  const inactiveTabClass =
    "rounded-control border border-border-default bg-surface-subtle px-2.5 py-1 font-mono " +
    "text-[11px] text-fg-secondary transition-colors hover:border-border-strong " +
    "hover:bg-surface-elevated hover:text-fg-primary";

  const copySnippetButtonClass =
    "inline-flex items-center justify-center rounded-control border border-border-default " +
    "bg-surface-subtle px-3 py-1.5 font-mono text-xs font-medium text-fg-primary " +
    "transition-colors hover:border-border-strong hover:bg-surface-elevated";

  const rowButtonClass =
    "rounded border border-border-default px-2 py-1 font-mono text-[11px] text-fg-secondary " +
    "transition-colors hover:border-border-strong hover:bg-surface-elevated " +
    "hover:text-fg-primary disabled:cursor-not-allowed disabled:opacity-50";

  const editActiveButtonClass =
    "rounded border border-accent/50 bg-accent/10 px-2 py-1 font-mono text-[11px] " +
    "text-accent transition-colors disabled:cursor-not-allowed disabled:opacity-50";

  const editLabelClass = "font-mono text-[11px] uppercase tracking-wider text-fg-secondary";
</script>

<div class="space-y-6">
  <form id="machine-controls" method="GET" onsubmit={selectControl} hidden></form>
  <PageHeader title="Machines">
    Manage enrolled build workers and mint one-time pairing tokens.
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <LiveRefreshControl
          paused={paused || controlsActive}
          disabled={controlsActive}
          onToggle={togglePause}
          onRefresh={controlsActive ? undefined : () => void refresh()}
        />
        <Button
          type="submit"
          variant="primary"
          size="sm"
          form="machine-controls"
          name={pairingPanelOpen ? "hide" : "pair"}
          disabled={pending !== null}
          id="toggle-pairing-btn"
          aria-expanded={pairingPanelOpen}
          aria-controls="pairing-panel"
          class="min-h-9 font-mono"
        >
          {pairingPanelOpen ? "Hide pairing panel" : "Pair machine"}
        </Button>
      </div>
    {/snippet}
  </PageHeader>

  {#if pairingPanelOpen}
    <section id="pairing-panel" aria-label="Create pairing token">
      <SurfaceCard as="div" padding="sm" class="space-y-4">
        <div class="flex items-center justify-between">
          <h2 class="text-sm font-semibold text-fg-primary">Create pairing token</h2>
        </div>

        <form
          method="POST"
          action="?/pair"
          class="grid grid-cols-1 items-end gap-3 md:grid-cols-12"
          use:enhance={submit({ action: "pair" })}
        >
          <div class="space-y-1.5 md:col-span-4">
            <label
              for="machine-name"
              class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
            >
              Machine name
            </label>
            <TextInput
              id="machine-name"
              name="machineName"
              type="text"
              size="sm"
              mono
              required
              placeholder="homelab-3"
              maxlength={WORKER_NAME_SIZE_MAX}
              disabled={pending?.action === "pair"}
              bind:value={pairMachineName}
            />
          </div>

          <div class="space-y-1.5 md:col-span-4">
            <label
              for="machine-labels"
              class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
            >
              Labels
            </label>
            <TextInput
              id="machine-labels"
              name="labels"
              type="text"
              size="sm"
              mono
              placeholder="homelab, nix"
              maxlength={LABELS_INPUT_MAX}
              disabled={pending?.action === "pair"}
              bind:value={pairLabels}
            />
          </div>

          <div class="space-y-1.5 md:col-span-2">
            <label
              for="token-ttl"
              class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
            >
              TTL
            </label>
            <Select
              id="token-ttl"
              name="ttl"
              size="sm"
              disabled={pending?.action === "pair"}
              bind:value={pairTtl}
              class="font-mono"
            >
              <option value="15m">15m</option>
              <option value="1h">1h</option>
              <option value="24h">24h</option>
            </Select>
          </div>

          <div class="md:col-span-2">
            <Button
              type="submit"
              variant="primary"
              size="sm"
              fullWidth
              disabled={pending !== null}
              class="font-mono"
            >
              {pending?.action === "pair" ? "Creating…" : "Create token"}
            </Button>
          </div>
        </form>

        {#if failure?.action === "pair"}
          <AlertBanner tone="error">{failure.problem}</AlertBanner>
        {/if}

        {#if pairingToken}
          {@const issued = pairingToken}
          {@const setupSnippets = buildWorkerSetupSnippets(issued.machineName, workerServerUrl)}
          {@const activePlatform = WORKER_SETUP_PLATFORM_SPECS[setupPlatform]}
          {@const activeSnippet = setupSnippets[activePlatform.id]}
          <div
            role="group"
            aria-label="Issued pairing token"
            class="space-y-3 rounded-lg border border-status-ok-border bg-status-ok-bg px-4 py-3"
          >
            <div class="flex flex-col justify-between gap-3 md:flex-row md:items-center">
              <div class="flex flex-wrap items-center gap-3">
                <span class="inline-block h-1.5 w-1.5 shrink-0 rounded-full bg-status-ok-dot"
                ></span>
                <code class="break-all font-mono text-xs font-medium text-status-ok-text">
                  {issued.token}
                </code>
                <span
                  class="font-mono text-[11px] text-fg-secondary"
                  title={formatTime(issued.expiresAt)}
                >
                  {now ? formatExpiryCountdown(issued.expiresAt, now) : issued.expiresAt}
                </span>
              </div>
              <div class="flex flex-wrap items-center gap-2">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  id="copy-token-btn"
                  onclick={() => void copy.copy(issued.tokenId, issued.token)}
                  class="font-mono"
                >
                  {copyLabel}
                </Button>
                <Button
                  type="submit"
                  variant="secondary"
                  size="sm"
                  form="machine-controls"
                  name="dismiss"
                  class="font-mono"
                >
                  Dismiss
                </Button>
              </div>
            </div>

            <div class="space-y-2 border-t border-status-ok-border/60 pt-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div
                  role="tablist"
                  aria-label="Worker setup platform"
                  class="flex flex-wrap items-center gap-1.5"
                >
                  {#each WORKER_SETUP_PLATFORMS as platform (platform.id)}
                    {@const selected = activePlatform.id === platform.id}
                    <button
                      type="button"
                      role="tab"
                      id={`setup-tab-${platform.id}`}
                      aria-selected={selected}
                      aria-controls={`setup-panel-${platform.id}`}
                      tabindex={selected ? 0 : -1}
                      onclick={() => {
                        setupPlatform = platform.id;
                      }}
                      onkeydown={(event) => handleSetupTabKeydown(event, platform.id)}
                      class={selected ? activeTabClass : inactiveTabClass}
                    >
                      {platform.label}
                    </button>
                  {/each}
                </div>
                <CopyButton
                  value={activeSnippet}
                  label={activePlatform.copyLabel}
                  statusMessage={`${activePlatform.label} setup copied to clipboard`}
                  errorMessage={`Could not copy ${activePlatform.label} setup`}
                  class={copySnippetButtonClass}
                />
              </div>

              {#each WORKER_SETUP_PLATFORMS as platform (platform.id)}
                {@const selected = activePlatform.id === platform.id}
                <div
                  role="tabpanel"
                  id={`setup-panel-${platform.id}`}
                  aria-labelledby={`setup-tab-${platform.id}`}
                  tabindex={selected ? 0 : undefined}
                  hidden={!selected}
                >
                  <pre
                    class="overflow-x-auto rounded border border-border-default bg-canvas px-3 py-2
                           font-mono text-[11px] leading-relaxed text-fg-primary"><code
                      >{setupSnippets[platform.id]}</code
                    ></pre>
                </div>
              {/each}

              <p class="text-[11px] leading-relaxed text-fg-secondary">
                Use a plain <code class="font-mono text-fg-primary">http://</code> gRPC endpoint
                (garimpo-worker currently rejects
                <code class="font-mono text-fg-primary">https://</code>). If using
                <code class="font-mono text-fg-primary">preset = "workstation"</code> on NixOS or
                nix-darwin, set
                <code class="font-mono text-fg-primary">availabilityGate.enable = false;</code>
                until <code class="font-mono text-fg-primary">--gate-cmd</code> is supported (and
                omit <code class="font-mono text-fg-primary">user</code> on nix-darwin).
              </p>
            </div>
          </div>
        {/if}
      </SurfaceCard>
    </section>
  {/if}

  {#if rowError}
    <AlertBanner tone="error">
      {rowError}
      {#snippet action()}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={() => {
            failure = null;
          }}
          class="font-mono"
        >
          Dismiss
        </Button>
      {/snippet}
    </AlertBanner>
  {/if}

  {#if data.problem}
    <AlertBanner tone="error">Could not list machines: {data.problem}</AlertBanner>
  {:else if data.workers.length === 0}
    <SurfaceCard as="div" padding="sm">
      <p class="text-sm text-fg-secondary">
        No machines enrolled yet. Use <strong class="font-medium text-fg-primary"
          >Pair machine</strong
        >
        above or create a pairing token with
        <code class="font-mono text-fg-primary">garimpo admin pairing-token create</code>
        and pass it to <code class="font-mono text-fg-primary">garimpo-worker</code> via
        <code class="font-mono text-fg-primary">--token-file</code>.
      </p>
    </SurfaceCard>
  {:else}
    <DataTable caption="Machines" columns={machineColumns} density="compact">
      {#each data.workers as worker (worker.id)}
        {@const isEditing = activeRow?.kind === "edit" && activeRow.id === worker.id}
        {@const isConfirmingRevoke = activeRow?.kind === "revoke" && activeRow.id === worker.id}
        {@const busy = pending !== null}
        {@const isRevoked = worker.status === "revoked"}
        <tr
          class={[
            "transition-colors hover:bg-surface-subtle",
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
              {workerOsLabel(worker.os)} / {workerArchLabel(worker.arch)}
            </div>
          </td>

          <td class="whitespace-nowrap px-3 py-3">
            <div class="inline-flex flex-nowrap items-center gap-1.5">
              <StatusBadge
                tone={workerStatusTone(worker.status)}
                label={worker.status}
                size="sm"
                live={false}
              />
              {#if worker.paused}
                <StatusBadge tone="neutral" label="paused" size="sm" live={false} />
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
            {#if !canManage(worker)}
              <span class="font-mono text-[11px] text-fg-muted"
                >{isRevoked ? "Revoked" : "Unavailable"}</span
              >
            {:else if isConfirmingRevoke}
              <div class="inline-flex items-center gap-1.5">
                <span class="font-mono text-[11px] text-status-error-text">
                  Revoke {worker.name}?
                </span>
                <form
                  method="POST"
                  action="?/revoke"
                  class="inline"
                  use:enhance={submit({ action: "revoke", id: worker.id })}
                >
                  <input type="hidden" name="workerId" value={worker.id} />
                  <button
                    type="submit"
                    disabled={busy}
                    class="rounded border border-status-error-border bg-status-error-bg px-2 py-1
                           font-mono text-[11px] font-medium text-status-error-text
                           transition-colors hover:border-status-error-dot/50
                           disabled:cursor-not-allowed disabled:opacity-50"
                  >
                    {pending?.action === "revoke" && pending.id === worker.id
                      ? "Revoking…"
                      : "Confirm revoke"}
                  </button>
                </form>
                <button
                  type="submit"
                  form="machine-controls"
                  name="cancel"
                  disabled={busy}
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
                  use:enhance={submit({ action: "togglePause", id: worker.id })}
                >
                  <input type="hidden" name="workerId" value={worker.id} />
                  <input type="hidden" name="paused" value={worker.paused ? "false" : "true"} />
                  <button type="submit" disabled={busy} class={rowButtonClass}>
                    {#if pending?.action === "togglePause" && pending.id === worker.id}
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
                    use:enhance={submit({ action: "drain", id: worker.id })}
                  >
                    <input type="hidden" name="workerId" value={worker.id} />
                    <button type="submit" disabled={busy} class={rowButtonClass}>
                      {pending?.action === "drain" && pending.id === worker.id
                        ? "Draining…"
                        : "Drain"}
                    </button>
                  </form>
                {/if}

                <button
                  type="submit"
                  form="machine-controls"
                  name={isEditing ? "cancel" : "edit"}
                  value={worker.id}
                  disabled={busy}
                  aria-expanded={isEditing}
                  class={isEditing ? editActiveButtonClass : rowButtonClass}
                >
                  Edit
                </button>

                <button
                  type="submit"
                  form="machine-controls"
                  name="revoke"
                  value={worker.id}
                  disabled={busy}
                  class="rounded border border-status-error-border px-2 py-1 font-mono text-[11px]
                         text-status-error-text transition-colors hover:bg-status-error-bg
                         disabled:cursor-not-allowed disabled:opacity-50"
                >
                  Revoke
                </button>
              </div>
            {/if}
          </td>
        </tr>

        {#if row?.kind === "edit" && isEditing}
          <tr class="bg-surface-elevated" id={`edit-row-${worker.id}`}>
            <td colspan="7" class="px-4 py-3">
              <form
                method="POST"
                action="?/update"
                class="space-y-2.5"
                use:enhance={submit({ action: "update", id: worker.id })}
              >
                <input type="hidden" name="originalSlots" value={row.originalSlots} />
                <input type="hidden" name="originalLabels" value={row.originalLabels} />
                <input type="hidden" name="workerId" value={worker.id} />
                <div class="flex flex-wrap items-center justify-between gap-4">
                  <div class="flex flex-wrap items-center gap-4">
                    <div class="flex items-center gap-2">
                      <label for={`edit-slots-${worker.id}`} class={editLabelClass}> Slots </label>
                      <TextInput
                        id={`edit-slots-${worker.id}`}
                        name="maxConcurrency"
                        type="text"
                        size="sm"
                        mono
                        inputmode="numeric"
                        required
                        disabled={busy}
                        bind:value={row.slots}
                        aria-invalid={activeEditErrors?.fieldErrors.maxConcurrency
                          ? "true"
                          : undefined}
                        class="max-w-20"
                      />
                    </div>
                    <div class="flex items-center gap-2">
                      <label for={`edit-labels-${worker.id}`} class={editLabelClass}>
                        Labels
                      </label>
                      <TextInput
                        id={`edit-labels-${worker.id}`}
                        name="labels"
                        type="text"
                        size="sm"
                        mono
                        placeholder="homelab, nix"
                        disabled={busy}
                        maxlength={LABELS_INPUT_MAX}
                        bind:value={row.labels}
                        aria-invalid={activeEditErrors?.fieldErrors.labels ? "true" : undefined}
                        class="max-w-64"
                      />
                    </div>
                  </div>

                  <div class="flex items-center gap-2">
                    <Button
                      type="submit"
                      variant="primary"
                      size="sm"
                      disabled={busy}
                      class="font-mono"
                    >
                      {pending?.action === "update" && pending.id === worker.id
                        ? "Saving…"
                        : "Save"}
                    </Button>
                    <Button
                      type="submit"
                      variant="secondary"
                      size="sm"
                      form="machine-controls"
                      name="cancel"
                      formnovalidate
                      disabled={busy}
                      class="font-mono"
                    >
                      Cancel
                    </Button>
                  </div>
                </div>

                {#if activeEditErrors}
                  {@const { labels, maxConcurrency } = activeEditErrors.fieldErrors}
                  <div role="alert" class="space-y-1 text-xs text-status-error-text">
                    {#if maxConcurrency}
                      <p>{maxConcurrency}</p>
                    {/if}
                    {#if labels}
                      <p>{labels}</p>
                    {/if}
                    {#if !maxConcurrency && !labels}
                      <p>{activeEditErrors.problem}</p>
                    {/if}
                  </div>
                {/if}
              </form>
            </td>
          </tr>
        {/if}
      {/each}
    </DataTable>
  {/if}
</div>
