<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { utcTitle } from "$lib/format";
  import { untrack, tick } from "svelte";
  import { enhance } from "$app/forms";
  import { invalidate } from "$app/navigation";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import LiveRefreshControl from "$lib/components/ui/LiveRefreshControl.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SegmentedToggle, {
    type SegmentedToggleOption,
  } from "$lib/components/ui/SegmentedToggle.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TabList from "$lib/components/ui/TabList.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { rowFailureFocusTargetId } from "$lib/machine-focus";
  import { workerArchLabel, workerOsLabel } from "$lib/labels";
  import {
    CODE_PROJECTS_INPUT_MAX,
    CODE_RULE_DEFAULT,
    DEFAULT_WORKER_SERVER_URL,
    DEPLOY_WORKER_LABEL,
    LABELS_INPUT_MAX,
    MACOS_ALWAYS_ON_AC_COMMANDS,
    MACOS_ALWAYS_ON_ALL_COMMANDS,
    MACOS_ALWAYS_ON_CLAMSHELL_COMMAND,
    MACOS_ALWAYS_ON_VERIFY_COMMANDS,
    PAIRING_TTL_DEFAULT,
    PUBLISHER_EXAMPLE_KEY_NAME,
    PUBLISHER_EXAMPLE_MACHINE_NAME,
    WORKER_NAME_SIZE_MAX,
    WORKER_OWNER_SIZE_MAX,
    WORKER_SETUP_PLATFORMS,
    applyDeployLabel,
    buildPublisherDaemonConfig,
    buildPublisherKeygenCommands,
    buildPublisherPublishCommand,
    buildPublisherRegisterCommand,
    buildPublisherRevokeCommand,
    buildPairingRecoveryDraft,
    buildRevokedPublisherCleanupCommand,
    buildSopsTokenCommand,
    buildWorkerCliSnippet,
    buildWorkerSetupSnippets,
    canManageWorker as canManage,
    formatBlockedCiSlots,
    formatBytes,
    formatCodeRule,
    formatExpiryCountdown,
    formatMib,
    formatPublicKeyPreview,
    formatRelativeTime,
    formatWorkerBatchLane,
    formatWorkerBudget,
    formatWorkerBudgetBadges,
    formatNixDaemonMemory,
    formatWorkerBudgetLimit,
    formatWorkerGateLabel,
    formatWorkerHeadroom,
    hasDeployLabel,
    isHttpsServerUrl,
    isPairingTokenExpired,
    isRefuseAllCodeRule,
    nextRevokeFocusTargetId,
    pairingWorkerMode,
    parseCodeRuleKind,
    parsePairingTtlOption,
    parseWorkerOwner,
    parseWorkerServerUrl,
    summarizeCacheMachines,
    summarizeFleet,
    workerScheduleHref,
    workerStatusTone,
    type CodeRuleKind,
    type NixWorkstationBudgetMode,
    type NixWorkstationOptions,
    type OnboardingPreset,
    type PairingTokenView,
    type PairingTtlOption,
    type PairingWorkerMode,
    type SchedulingMode,
    type WorkerSetupPlatform,
    type WorkerView,
  } from "$lib/machines";
  import { createLivePoll } from "$lib/live-poll.svelte";
  import type { ActionData, PageData, SubmitFunction } from "./$types";

  const REFRESH_MS = 5_000;

  const machineColumns: DataTableColumns = [
    { label: "Machine" },
    { label: "Status" },
    { label: "Capacity" },
    { label: "Labels" },
    { label: "Heartbeat", align: "right" },
    { label: "Actions", align: "right" },
  ];

  const publisherColumns: DataTableColumns = [
    { label: "Machine", class: "whitespace-nowrap" },
    { label: "Status", class: "whitespace-nowrap" },
    { label: "Signing key", class: "whitespace-nowrap" },
    { label: "Registered", class: "whitespace-nowrap" },
    { label: "CLI commands", align: "right", class: "whitespace-nowrap" },
  ];

  const pairingModeOptions: readonly SegmentedToggleOption<PairingWorkerMode>[] = [
    { value: "standard", label: "Standard worker" },
    { value: "deploy", label: "Deploy worker (secrets)" },
  ];

  let { data, form = null }: { data: PageData; form?: ActionData } = $props();

  type Failure = Extract<NonNullable<ActionData>, { ok: false }>;
  type Row =
    | {
        kind: "edit";
        id: string;
        slots: string;
        labels: string;
        originalSlots: string;
        originalLabels: string;
        codeRule: string;
        codeProjects: string;
        originalCodeRule: string;
        originalCodeProjects: string;
        schedulingMode: SchedulingMode;
        originalSchedulingMode: SchedulingMode;
        budgetCoresMillicores: string;
        budgetMemoryMib: string;
        budgetMaxJobs: string;
        budgetMemoryFloorMib: string;
        originalBudgetCoresMillicores: string;
        originalBudgetMemoryMib: string;
        originalBudgetMaxJobs: string;
        originalBudgetMemoryFloorMib: string;
        fallback: boolean;
        originalFallback: boolean;
      }
    | { kind: "drain"; id: string }
    | { kind: "revoke"; id: string };

  function editRow(worker: WorkerView): Extract<Row, { kind: "edit" }> {
    const slots = String(worker.maxConcurrency);
    const labels = worker.labels.join(", ");
    const rule = worker.codeRule ?? CODE_RULE_DEFAULT;
    const projects = rule.projects.join(", ");
    const schedulingMode: SchedulingMode = worker.budgetLeasing ? "budget" : "fixed";
    const budgetCoresMillicores = worker.budget ? String(worker.budget.coresMillicores) : "";
    const budgetMemoryMib = worker.budget ? String(worker.budget.memoryMib) : "";
    const budgetMaxJobs = worker.budget ? String(worker.budget.maxJobs) : "";
    const budgetMemoryFloorMib = worker.budget ? String(worker.budget.memoryFloorMib) : "";
    const fallback = worker.fallback === true;
    return {
      kind: "edit",
      id: worker.id,
      slots,
      labels,
      originalSlots: slots,
      originalLabels: labels,
      codeRule: rule.kind,
      codeProjects: projects,
      originalCodeRule: rule.kind,
      originalCodeProjects: projects,
      schedulingMode,
      originalSchedulingMode: schedulingMode,
      budgetCoresMillicores,
      budgetMemoryMib,
      budgetMaxJobs,
      budgetMemoryFloorMib,
      originalBudgetCoresMillicores: budgetCoresMillicores,
      originalBudgetMemoryMib: budgetMemoryMib,
      originalBudgetMaxJobs: budgetMaxJobs,
      originalBudgetMemoryFloorMib: budgetMemoryFloorMib,
      fallback,
      originalFallback: fallback,
    };
  }

  function initialRow(): Row | null {
    if (form && !form.ok) {
      if (form.action === "update") {
        const worker = data.workers.find((item) => item.id === form.workerId && canManage(item));
        if (!worker) return null;
        return {
          ...editRow(worker),
          slots: form.values.maxConcurrency,
          labels: form.values.labels,
          originalSlots: form.values.originalSlots,
          originalLabels: form.values.originalLabels,
          codeRule: form.values.codeRule,
          codeProjects: form.values.codeProjects,
          originalCodeRule: form.values.originalCodeRule,
          originalCodeProjects: form.values.originalCodeProjects,
          schedulingMode: form.values.schedulingMode === "budget" ? "budget" : "fixed",
          originalSchedulingMode:
            form.values.originalSchedulingMode === "budget" ? "budget" : "fixed",
          budgetCoresMillicores: form.values.budgetCoresMillicores,
          budgetMemoryMib: form.values.budgetMemoryMib,
          budgetMaxJobs: form.values.budgetMaxJobs,
          budgetMemoryFloorMib: form.values.budgetMemoryFloorMib,
          originalBudgetCoresMillicores: form.values.originalBudgetCoresMillicores,
          originalBudgetMemoryMib: form.values.originalBudgetMemoryMib,
          originalBudgetMaxJobs: form.values.originalBudgetMaxJobs,
          originalBudgetMemoryFloorMib: form.values.originalBudgetMemoryFloorMib,
          fallback: form.values.fallback,
          originalFallback: form.values.originalFallback,
        };
      }
      if (form.action === "drain") {
        const worker = data.workers.find(
          (item) => item.id === form.workerId && canManage(item) && item.status !== "draining",
        );
        if (worker) return { kind: "drain", id: worker.id };
      }
      if (form.action === "revoke") {
        const worker = data.workers.find((item) => item.id === form.workerId && canManage(item));
        if (worker) return { kind: "revoke", id: worker.id };
      }
    }
    if (data.controls?.edit) {
      const worker = data.workers.find(
        (item) => item.id === data.controls?.edit && canManage(item),
      );
      if (worker) return editRow(worker);
    }
    if (data.controls?.drain) {
      const worker = data.workers.find(
        (item) => item.id === data.controls?.drain && canManage(item) && item.status !== "draining",
      );
      if (worker) return { kind: "drain", id: worker.id };
    }
    if (data.controls?.revoke) {
      const worker = data.workers.find(
        (item) => item.id === data.controls?.revoke && canManage(item),
      );
      if (worker) return { kind: "revoke", id: worker.id };
    }
    return null;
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
  let pairLabels = $state(
    untrack(() => {
      if (failure?.action === "pair") {
        return failure.values.labels;
      }
      if (form?.action === "pair" && form.ok) {
        return nextPairLabels(form.pairing);
      }
      return data.controls?.preset === "deploy" ? DEPLOY_WORKER_LABEL : "";
    }),
  );
  const pairingMode = $derived(pairingWorkerMode(pairLabels));
  let pairCodeRule = $state<CodeRuleKind>(
    untrack(() =>
      failure?.action === "pair"
        ? (parseCodeRuleKind(failure.values.codeRule) ?? CODE_RULE_DEFAULT.kind)
        : CODE_RULE_DEFAULT.kind,
    ),
  );
  let pairCodeProjects = $state(
    untrack(() => (failure?.action === "pair" ? failure.values.codeProjects : "")),
  );
  let pairTtl = $state<PairingTtlOption>(
    untrack(() =>
      failure?.action === "pair"
        ? (parsePairingTtlOption(failure.values.ttl) ?? PAIRING_TTL_DEFAULT)
        : PAIRING_TTL_DEFAULT,
    ),
  );
  let setupPlatform = $state<WorkerSetupPlatform>("cli");
  let onboardingPreset = $state<OnboardingPreset>("dedicated");
  let onboardingOwner = $state("");
  let onboardingBudgetMode = $state<NixWorkstationBudgetMode>("none");
  const parsedOnboardingOwner = $derived(parseWorkerOwner(onboardingOwner));
  let serverUrl = $state<string>(
    untrack(() => {
      const parsed =
        data.workerServerUrl === undefined ? null : parseWorkerServerUrl(data.workerServerUrl);
      return parsed?.ok ? parsed.value : DEFAULT_WORKER_SERVER_URL;
    }),
  );
  type Pending =
    | { action: "pair" }
    | {
        action: Exclude<NonNullable<ActionData>["action"], "pair">;
        id: string;
      };
  let pending = $state<Pending | null>(null);
  let now = $state<Date | null>(null);
  let expandedDetails = $state<Record<string, boolean>>({});

  function toggleDetails(workerId: string) {
    expandedDetails[workerId] = !expandedDetails[workerId];
  }

  const fleet = $derived(summarizeFleet(data.workers));
  const publisherKeygenCommand = buildPublisherKeygenCommands(PUBLISHER_EXAMPLE_KEY_NAME);
  const publisherDaemonConfig = buildPublisherDaemonConfig(PUBLISHER_EXAMPLE_KEY_NAME);
  const publisherRegisterCommand = buildPublisherRegisterCommand(
    PUBLISHER_EXAMPLE_MACHINE_NAME,
    PUBLISHER_EXAMPLE_KEY_NAME,
  );
  const parsedServerUrl = $derived(parseWorkerServerUrl(serverUrl));
  const publisherSetupPublishCommand = $derived(
    parsedServerUrl.ok
      ? buildPublisherPublishCommand(PUBLISHER_EXAMPLE_MACHINE_NAME, parsedServerUrl.value)
      : null,
  );
  const serverUrlUsesHttps = $derived(isHttpsServerUrl(serverUrl));

  const activeRow = $derived(
    row &&
      data.workers.some(
        (w) =>
          w.id === row?.id && canManage(w) && (row?.kind !== "drain" || w.status !== "draining"),
      )
      ? row
      : null,
  );
  const activeEditErrors = $derived(
    failure?.action === "update" && activeRow?.kind === "edit" && failure.workerId === activeRow.id
      ? failure
      : null,
  );
  const rowFailure = $derived(
    failure && failure.action !== "pair" && !activeEditErrors ? failure : null,
  );
  const controlsActive = $derived(activeRow !== null || pending !== null);

  async function focusElementById(id: string | null) {
    if (!id || typeof document === "undefined") {
      return;
    }
    await tick();
    const element = document.getElementById(id);
    if (element instanceof HTMLElement) {
      element.focus();
    }
  }

  function nextPairLabels(issued: PairingTokenView): string {
    return hasDeployLabel(issued.labels) ? DEPLOY_WORKER_LABEL : "";
  }

  function handlePairingModeChange(mode: PairingWorkerMode) {
    pairLabels = applyDeployLabel(pairLabels, mode === "deploy");
  }

  function cancelActiveRow() {
    const targetId = row ? `${row.kind}-btn-${row.id}` : null;
    row = null;
    if (failure?.action !== "pair") failure = null;
    void focusElementById(targetId);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.key !== "Escape" ||
      pending !== null ||
      activeRow === null ||
      event.isComposing ||
      !(event.target instanceof Element) ||
      !event.target.closest("[data-active-worker-row]")
    ) {
      return;
    }
    event.preventDefault();
    cancelActiveRow();
  }

  function mintFreshToken(issued: PairingTokenView) {
    const draft = buildPairingRecoveryDraft(issued);
    pairMachineName = draft.machineName;
    pairLabels = draft.labels;
    pairCodeRule = draft.codeRule;
    pairCodeProjects = draft.codeProjects;
    pairTtl = draft.ttl;
    if (failure?.action === "pair") failure = null;
    void focusElementById("machine-name");
  }

  function selectControl(event: SubmitEvent) {
    event.preventDefault();
    const button = event.submitter;
    if (pending !== null || !(button instanceof HTMLButtonElement)) return;
    switch (button.name) {
      case "pair":
        pairingPanelOpen = true;
        void focusElementById("machine-name");
        break;
      case "hide":
        pairingPanelOpen = false;
        void focusElementById("toggle-pairing-btn");
        break;
      case "dismiss":
        pairingToken = null;
        void focusElementById("machine-name");
        break;
      case "edit": {
        const worker = data.workers.find((item) => item.id === button.value && canManage(item));
        if (!worker) return;
        row = editRow(worker);
        failure = null;
        void focusElementById(`edit-slots-${worker.id}`);
        break;
      }
      case "drain": {
        const worker = data.workers.find(
          (item) => item.id === button.value && canManage(item) && item.status !== "draining",
        );
        if (!worker) return;
        row = { kind: "drain", id: worker.id };
        failure = null;
        void focusElementById(`cancel-drain-${worker.id}`);
        break;
      }
      case "revoke": {
        const worker = data.workers.find((item) => item.id === button.value && canManage(item));
        if (!worker) return;
        row = { kind: "revoke", id: worker.id };
        failure = null;
        void focusElementById(`cancel-revoke-${worker.id}`);
        break;
      }
      case "cancel":
        cancelActiveRow();
        break;
    }
  }

  async function invalidateMachines() {
    try {
      await invalidate("garimpo:machines");
      poll.setRefreshFailed(false);
    } catch (caught) {
      poll.setRefreshFailed(true);
      console.error("Refreshing machines failed:", caught);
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
      if (action === "pair") {
        pairingToken = null;
      }
      return async ({ result, update }) => {
        let nextFocusId: string | null = null;
        try {
          if (result.type === "success" && result.data) {
            if (result.data.action === "pair") {
              pairingToken = result.data.pairing;
              if (hasDeployLabel(result.data.pairing.labels)) {
                onboardingBudgetMode = "none";
                if (setupPlatform === "darwin") {
                  setupPlatform = "cli";
                }
              }
              pairMachineName = "";
              pairLabels = nextPairLabels(result.data.pairing);
              pairCodeRule = CODE_RULE_DEFAULT.kind;
              pairCodeProjects = "";
              pairTtl = PAIRING_TTL_DEFAULT;
              nextFocusId = isPairingTokenExpired(result.data.pairing.expiresAt)
                ? "mint-fresh-token-btn"
                : "copy-pairing-token-btn";
            } else if (action === "revoke") {
              const workersBefore = data.workers;
              row = null;
              await invalidateMachines();
              nextFocusId = nextRevokeFocusTargetId(workersBefore, data.workers, operation.id);
            } else {
              if (action === "update" || action === "clearBudget") {
                nextFocusId = `edit-btn-${operation.id}`;
                row = null;
              } else if (action === "drain") {
                nextFocusId = `undrain-btn-${operation.id}`;
                row = null;
              } else if (action === "undrain") {
                nextFocusId = `drain-btn-${operation.id}`;
              } else if (action === "togglePause") {
                nextFocusId = `pause-btn-${operation.id}`;
              }
              await invalidateMachines();
            }
          } else if (result.type === "failure" && result.data) {
            failure = result.data;
            if (action !== "pair" && (result.status === 404 || result.status === 412)) {
              row = null;
              await invalidateMachines();
            }
          } else {
            await update();
          }
        } finally {
          pending = null;
        }
        if (nextFocusId) {
          await focusElementById(nextFocusId);
        }
      };
    };
  }

  const poll = createLivePoll({
    intervalMs: REFRESH_MS,
    refresh: async () => {
      await invalidate("garimpo:machines");
    },
    errorMessage: "Refreshing machines failed:",
    enabled: () => !controlsActive,
  });

  $effect(() => {
    if (!pairingPanelOpen || !pairingToken) return;
    now = new Date();
    const timer = setInterval(() => {
      now = new Date();
    }, 1_000);
    return () => clearInterval(timer);
  });

  const editLabelClass = "font-mono text-[11px] uppercase tracking-wider text-fg-secondary";
  const inlineCodeClass = "font-mono text-fg-primary";
</script>

{#snippet codeRuleOptions()}
  <option value="named-projects">only projects</option>
  <option value="person-pushed">{formatCodeRule({ kind: "person-pushed", projects: [] })}</option>
  <option value="any-run">any run</option>
{/snippet}

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-6">
  {#snippet invalidUrlNotice(target: string)}
    <p class="rounded-control border border-border-default bg-canvas p-3 text-xs text-fg-secondary">
      Enter a valid <code class={inlineCodeClass}>http://</code> URL above to view {target}.
    </p>
  {/snippet}
  {#snippet invalidOwnerNotice(target: string)}
    <p class="rounded-control border border-border-default bg-canvas p-3 text-xs text-fg-secondary">
      Enter a valid Unix user name for <code class={inlineCodeClass}>Owner</code> above (or leave it
      blank) to view {target}.
    </p>
  {/snippet}
  {#snippet serverUrlHint(hintId: string)}
    {#if !parsedServerUrl.ok}
      <AlertBanner id={hintId} tone="warning">
        {#if serverUrlUsesHttps}
          <code>garimpo-worker</code> currently rejects <code>https://</code> endpoints. Use plain
          <code>http://</code> over Tailscale or LAN (for example
          <code>http://garimpo.tail174781.ts.net:50051</code>).
        {:else}
          {parsedServerUrl.problem}
        {/if}
      </AlertBanner>
    {:else}
      <p id={hintId} class="text-xs text-fg-secondary">
        Use the plain <code class={inlineCodeClass}>http://</code> gRPC endpoint over Tailscale or
        LAN (<code class={inlineCodeClass}>garimpo-worker</code> rejects
        <code class={inlineCodeClass}>https://</code>).
      </p>
    {/if}
  {/snippet}
  {#snippet nixPresetControls(platform: "nixos" | "darwin", isDeploy: boolean)}
    <div class="space-y-2">
      <div class="flex flex-wrap items-end gap-3">
        <div class="w-44 space-y-1.5">
          <label
            for={`onboarding-preset-${platform}`}
            class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
          >
            Role preset
          </label>
          <SelectInput
            id={`onboarding-preset-${platform}`}
            name={`onboardingPreset-${platform}`}
            size="sm"
            bind:value={onboardingPreset}
          >
            <option value="dedicated">dedicated</option>
            <option value="workstation">workstation</option>
          </SelectInput>
        </div>
        {#if onboardingPreset === "workstation"}
          <div class="w-44 space-y-1.5">
            <label
              for={`onboarding-owner-${platform}`}
              class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
            >
              Owner
            </label>
            <TextInput
              id={`onboarding-owner-${platform}`}
              name={`onboardingOwner-${platform}`}
              type="text"
              size="sm"
              mono
              maxlength={WORKER_OWNER_SIZE_MAX}
              bind:value={onboardingOwner}
              aria-invalid={!parsedOnboardingOwner.ok ? "true" : undefined}
              aria-describedby={!parsedOnboardingOwner.ok
                ? `onboarding-owner-hint-${platform}`
                : undefined}
              placeholder={platform === "nixos" ? "your-linux-user" : "your-mac-user"}
            />
          </div>
          <CheckboxInput
            id={`onboarding-budgets-${platform}`}
            label="Include ownerBudgets (away and present)"
            disabled={isDeploy}
            checked={!isDeploy && onboardingBudgetMode !== "none"}
            onchange={(event) => {
              onboardingBudgetMode = event.currentTarget.checked ? "budgets" : "none";
            }}
          />
          {#if platform === "nixos"}
            <CheckboxInput
              id="onboarding-batch-nixos"
              label="Enable batch lane (batch.enable)"
              disabled={isDeploy || onboardingBudgetMode === "none"}
              checked={!isDeploy && onboardingBudgetMode === "budgets-and-batch"}
              onchange={(event) => {
                onboardingBudgetMode = event.currentTarget.checked
                  ? "budgets-and-batch"
                  : "budgets";
              }}
            />
          {/if}
        {/if}
      </div>
      {#if onboardingPreset === "workstation" && !parsedOnboardingOwner.ok}
        <AlertBanner id={`onboarding-owner-hint-${platform}`} tone="warning">
          {parsedOnboardingOwner.problem}
        </AlertBanner>
      {/if}
      {#if onboardingPreset === "workstation" && isDeploy}
        <p class="text-xs text-fg-secondary">
          Deploy workers cannot use <code class={inlineCodeClass}>ownerBudgets</code> or
          <code class={inlineCodeClass}>batch.enable</code>.
        </p>
      {/if}
    </div>
  {/snippet}
  <form id="machine-controls" method="GET" onsubmit={selectControl} hidden></form>
  <PageHeader title="Machines">
    Manage enrolled build workers and mint one-time pairing tokens.
    {#snippet status()}
      <div class="flex flex-wrap items-center gap-3">
        <LiveRefreshControl
          paused={poll.effectivePaused}
          disabled={controlsActive}
          status={poll.status}
          refreshing={poll.refreshing}
          onToggle={poll.togglePause}
          onRefresh={controlsActive ? undefined : () => void poll.refresh()}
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
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h2 class="text-sm font-semibold text-fg-primary">Create pairing token</h2>
          <SegmentedToggle
            label="Worker mode"
            hideLabel
            tone="strong"
            options={pairingModeOptions}
            value={pairingMode}
            disabled={pending?.action === "pair"}
            onchange={handlePairingModeChange}
          />
        </div>

        <form
          method="POST"
          action="?/pair"
          class="grid grid-cols-1 items-end gap-3 md:grid-cols-12"
          use:enhance={submit({ action: "pair" })}
        >
          <div class="space-y-1.5 md:col-span-5">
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
              placeholder={pairingMode === "deploy" ? "deploy-linux-1" : "homelab-3"}
              maxlength={WORKER_NAME_SIZE_MAX}
              disabled={pending?.action === "pair"}
              bind:value={pairMachineName}
            />
          </div>

          <div class="space-y-1.5 md:col-span-5">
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
              placeholder={pairingMode === "deploy" ? "deploy, nix" : "homelab, nix"}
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
            <SelectInput
              id="token-ttl"
              name="ttl"
              size="sm"
              disabled={pending?.action === "pair"}
              bind:value={pairTtl}
            >
              <option value="15m">15m</option>
              <option value="1h">1h</option>
              <option value="24h">24h</option>
            </SelectInput>
          </div>

          <div class="space-y-1.5 md:col-span-4">
            <label
              for="machine-code-rule"
              class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
            >
              Accepts
            </label>
            <SelectInput
              id="machine-code-rule"
              name="codeRule"
              size="sm"
              disabled={pending?.action === "pair"}
              bind:value={pairCodeRule}
            >
              {@render codeRuleOptions()}
            </SelectInput>
          </div>

          {#if pairCodeRule === "named-projects"}
            <div class="space-y-1.5 md:col-span-6">
              <label
                for="machine-code-projects"
                class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
              >
                Accepted projects
              </label>
              <TextInput
                id="machine-code-projects"
                name="codeProjects"
                type="text"
                size="sm"
                mono
                placeholder="blank accepts nothing"
                maxlength={CODE_PROJECTS_INPUT_MAX}
                disabled={pending?.action === "pair"}
                bind:value={pairCodeProjects}
              />
            </div>
          {/if}

          <div class={["md:col-span-2", pairCodeRule !== "named-projects" && "md:col-start-11"]}>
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

        {#if pairCodeRule === "named-projects" && pairCodeProjects.trim() === ""}
          <AlertBanner tone="warning">
            Leaving Accepted projects blank pairs a worker that accepts nothing yet. Enter project
            slugs or choose another rule before minting.
          </AlertBanner>
        {/if}

        {#if pairingMode === "deploy"}
          <AlertBanner tone="warning">
            Deploy workers run only secret-bearing steps on Linux and are isolated from ordinary
            jobs. Pass <code class={inlineCodeClass}>--label deploy</code> on every start and keep
            <code class={inlineCodeClass}>services.garimpo-worker.caches</code> empty.
          </AlertBanner>
        {/if}

        {#if failure?.action === "pair"}
          <AlertBanner tone="error">{failure.problem}</AlertBanner>
        {/if}

        {#if pairingToken}
          {@const issued = pairingToken}
          {@const issuedHasDeploy = hasDeployLabel(issued.labels)}
          {@const setupPlatformItems = issuedHasDeploy
            ? WORKER_SETUP_PLATFORMS.map((platform) =>
                platform.id === "darwin" ? { ...platform, warning: true } : platform,
              )
            : WORKER_SETUP_PLATFORMS}
          {@const tokenExpired = isPairingTokenExpired(issued.expiresAt, now ?? new Date())}
          {@const issuedAcceptsSummary = issued.codeRule ? formatCodeRule(issued.codeRule) : null}
          {@const effectiveBudgetMode: NixWorkstationBudgetMode = issuedHasDeploy
            ? "none"
            : onboardingBudgetMode}
          {@const nixWorkstationOptions: NixWorkstationOptions | undefined =
            onboardingPreset === "workstation" && parsedOnboardingOwner.ok
              ? {
                  owner: parsedOnboardingOwner.value,
                  budgetMode: effectiveBudgetMode,
                }
              : undefined}
          {@const sopsCommand = buildSopsTokenCommand(issued.machineName)}
          {@const cliSnippet = parsedServerUrl.ok
            ? buildWorkerCliSnippet(issued.machineName, parsedServerUrl.value, issued.labels)
            : null}
          {@const setupSnippets =
            parsedServerUrl.ok && (onboardingPreset !== "workstation" || parsedOnboardingOwner.ok)
              ? buildWorkerSetupSnippets(
                  issued.machineName,
                  parsedServerUrl.value,
                  onboardingPreset,
                  issued.labels,
                  nixWorkstationOptions,
                )
              : null}
          <div
            role="group"
            aria-label="Issued pairing token"
            class={[
              "space-y-4 rounded-lg border px-4 py-3.5",
              tokenExpired
                ? "border-status-error-border bg-status-error-bg"
                : "border-status-ok-border bg-status-ok-bg",
            ]}
          >
            <div class="flex flex-col justify-between gap-3 md:flex-row md:items-center">
              <div class="flex flex-wrap items-center gap-3">
                <span
                  aria-hidden="true"
                  class={[
                    "inline-block h-1.5 w-1.5 shrink-0 rounded-full",
                    tokenExpired ? "bg-status-error-dot" : "bg-status-ok-dot",
                  ]}
                ></span>
                <code
                  class={[
                    "break-all font-mono text-xs font-medium",
                    tokenExpired ? "text-status-error-text" : "text-status-ok-text",
                  ]}
                >
                  {issued.token}
                </code>
                {#if tokenExpired}
                  <span
                    class="inline-flex items-center rounded border border-status-error-border
                           bg-status-error-bg px-2 py-0.5 font-mono text-[11px] font-medium
                           text-status-error-text"
                    title={utcTitle(issued.expiresAt)}
                  >
                    Expired
                  </span>
                {:else}
                  <span class="font-mono text-[11px] text-fg-secondary">
                    {#if now}{formatExpiryCountdown(issued.expiresAt, now)}{" · "}
                    {/if}<Timestamp iso={issued.expiresAt} />
                  </span>
                {/if}
                {#if issuedAcceptsSummary}
                  <span
                    class="inline-flex items-center rounded border border-border-default bg-surface
                           px-2 py-0.5 font-mono text-[11px] text-fg-secondary"
                  >
                    Accepts: {issuedAcceptsSummary}
                  </span>
                {/if}
              </div>
              <div class="flex flex-wrap items-center gap-2">
                {#if tokenExpired}
                  <Button
                    id="mint-fresh-token-btn"
                    type="button"
                    variant="primary"
                    size="sm"
                    disabled={pending !== null}
                    onclick={() => mintFreshToken(issued)}
                    class="font-mono"
                  >
                    Mint fresh token
                  </Button>
                {/if}
                <CopyButton
                  id="copy-pairing-token-btn"
                  value={issued.token}
                  label="Copy token"
                  statusMessage="Pairing token copied"
                  errorMessage="Could not copy pairing token"
                  disabled={tokenExpired}
                  canCopy={() => {
                    now = new Date();
                    return !isPairingTokenExpired(issued.expiresAt, now);
                  }}
                  variant="secondary"
                  size="sm"
                  class="font-mono"
                />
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

            <div class="space-y-3 rounded-lg border border-border-default bg-surface p-3.5">
              <TabList
                label="Worker setup platform"
                items={setupPlatformItems}
                bind:value={setupPlatform}
                tabIdPrefix="setup-tab"
                panelIdPrefix="setup-panel"
              />

              <div class="space-y-1.5">
                <label
                  for="onboarding-server-url"
                  class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
                >
                  Server URL (plain http:// gRPC)
                </label>
                <TextInput
                  id="onboarding-server-url"
                  name="onboardingServerUrl"
                  type="text"
                  size="sm"
                  mono
                  bind:value={serverUrl}
                  aria-invalid={!parsedServerUrl.ok ? "true" : undefined}
                  aria-describedby="onboarding-server-url-hint"
                  placeholder={DEFAULT_WORKER_SERVER_URL}
                />
              </div>

              {@render serverUrlHint("onboarding-server-url-hint")}

              <div
                role="tabpanel"
                id="setup-panel-cli"
                aria-labelledby="setup-tab-cli"
                tabindex={setupPlatform === "cli" ? 0 : undefined}
                hidden={setupPlatform !== "cli"}
                class="space-y-3"
              >
                <p class="text-xs text-fg-secondary">
                  Write the pairing token to a <code class="font-mono text-fg-primary">0600</code>
                  file (for example
                  <code class="font-mono text-fg-primary">/etc/garimpo-worker/token</code>) and
                  launch <code class="font-mono text-fg-primary">garimpo-worker</code>:
                </p>
                <div class="space-y-1.5">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                      Linux CLI command
                    </span>
                    {#if cliSnippet}
                      <CopyButton
                        value={cliSnippet}
                        label="Copy command"
                        statusMessage="CLI command copied"
                        errorMessage="Could not copy CLI command"
                        variant="secondary"
                        size="sm"
                        class="font-mono"
                      />
                    {/if}
                  </div>
                  {#if cliSnippet}
                    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                    <pre
                      tabindex="0"
                      role="region"
                      aria-label="Linux CLI command"
                      class="overflow-x-auto rounded-control border border-border-default bg-canvas
                             p-3 font-mono text-xs text-fg-primary"><code>{cliSnippet}</code></pre>
                  {:else}
                    {@render invalidUrlNotice("the CLI command")}
                  {/if}
                </div>
              </div>

              <div
                role="tabpanel"
                id="setup-panel-nixos"
                aria-labelledby="setup-tab-nixos"
                tabindex={setupPlatform === "nixos" ? 0 : undefined}
                hidden={setupPlatform !== "nixos"}
                class="space-y-3"
              >
                {@render nixPresetControls("nixos", issuedHasDeploy)}

                <p class="text-xs text-fg-secondary">
                  Import <code class="font-mono text-fg-primary"
                    >garimpo.nixosModules.garimpo-worker</code
                  >, store the pairing token outside
                  <code class="font-mono text-fg-primary">/nix/store</code>
                  via <code class="font-mono text-fg-primary">sops</code>, and run
                  <code class="font-mono text-fg-primary">sudo nixos-rebuild switch</code>.
                </p>

                <div class="space-y-1.5">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                      1. Store pairing token with sops
                    </span>
                    <CopyButton
                      value={sopsCommand}
                      label="Copy sops command"
                      statusMessage="sops command copied"
                      errorMessage="Could not copy sops command"
                      variant="secondary"
                      size="sm"
                      class="font-mono"
                    />
                  </div>
                  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                  <pre
                    tabindex="0"
                    role="region"
                    aria-label="Store pairing token with sops command"
                    class="overflow-x-auto rounded-control border border-border-default bg-canvas
                           p-3 font-mono text-xs text-fg-primary"><code>{sopsCommand}</code></pre>
                </div>

                <div class="space-y-1.5">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                      2. NixOS host configuration ({onboardingPreset})
                    </span>
                    {#if setupSnippets}
                      <CopyButton
                        value={setupSnippets.nixos}
                        label="Copy NixOS config"
                        statusMessage="NixOS config copied"
                        errorMessage="Could not copy NixOS config"
                        variant="secondary"
                        size="sm"
                        class="font-mono"
                      />
                    {/if}
                  </div>
                  {#if setupSnippets}
                    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                    <pre
                      tabindex="0"
                      role="region"
                      aria-label={`NixOS host configuration (${onboardingPreset})`}
                      class="overflow-x-auto rounded-control border border-border-default bg-canvas
                             p-3 font-mono text-xs text-fg-primary"><code
                        >{setupSnippets.nixos}</code
                      ></pre>
                  {:else if !parsedServerUrl.ok}
                    {@render invalidUrlNotice("the NixOS configuration")}
                  {:else}
                    {@render invalidOwnerNotice("the NixOS configuration")}
                  {/if}
                </div>

                <p class="text-xs text-fg-secondary">
                  {#if onboardingPreset === "workstation"}
                    <code class={inlineCodeClass}>ownerBudgets</code> throttles worker capacity
                    while the owner is active at the console and expands capacity when away; set
                    <code class={inlineCodeClass}>owner</code> so that user can pause or inspect
                    state without root via <code class={inlineCodeClass}>garimpo-worker-ctl</code>.
                  {:else}
                    <code class={inlineCodeClass}>preset = "workstation"</code> enables
                    <code class={inlineCodeClass}>availabilityGate.enable</code>
                    (passing <code class={inlineCodeClass}>--gate-cmd</code>) with 80% lease / 85%
                    stop disk limits, automatic Nix store GC, optional
                    <code class={inlineCodeClass}>ownerBudgets</code>, and non-root
                    <code class={inlineCodeClass}>garimpo-worker-ctl</code> control.
                  {/if}
                </p>
              </div>

              <div
                role="tabpanel"
                id="setup-panel-darwin"
                aria-labelledby="setup-tab-darwin"
                tabindex={setupPlatform === "darwin" ? 0 : undefined}
                hidden={setupPlatform !== "darwin"}
                class="space-y-3"
              >
                {#if issuedHasDeploy}
                  <AlertBanner tone="warning" title="macOS workers fail secret-bearing steps">
                    Secret-bearing steps require Linux for leftover-process cleanup and fail on
                    macOS (<code class={inlineCodeClass}>nix-darwin</code>) workers. Use the Linux
                    CLI or NixOS setup tab for a
                    <code class={inlineCodeClass}>--label deploy</code> worker.
                  </AlertBanner>
                {/if}
                {@render nixPresetControls("darwin", issuedHasDeploy)}
                <p class="text-xs text-fg-secondary">
                  Import <code class="font-mono text-fg-primary"
                    >garimpo.darwinModules.garimpo-worker</code
                  >, place the token outside
                  <code class="font-mono text-fg-primary">/nix/store</code>
                  (via <code class="font-mono text-fg-primary">sops</code> or a
                  <code class="font-mono text-fg-primary">0600</code> file readable by the worker
                  user), and run
                  <code class="font-mono text-fg-primary">sudo darwin-rebuild switch</code>.
                </p>

                <div class="space-y-1.5">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                      nix-darwin configuration ({onboardingPreset})
                    </span>
                    {#if setupSnippets}
                      <CopyButton
                        value={setupSnippets.darwin}
                        label="Copy macOS config"
                        statusMessage="macOS config copied"
                        errorMessage="Could not copy macOS config"
                        variant="secondary"
                        size="sm"
                        class="font-mono"
                      />
                    {/if}
                  </div>
                  {#if setupSnippets}
                    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                    <pre
                      tabindex="0"
                      role="region"
                      aria-label={`nix-darwin configuration (${onboardingPreset})`}
                      class="overflow-x-auto rounded-control border border-border-default bg-canvas
                             p-3 font-mono text-xs text-fg-primary"><code
                        >{setupSnippets.darwin}</code
                      ></pre>
                  {:else if !parsedServerUrl.ok}
                    {@render invalidUrlNotice("the nix-darwin configuration")}
                  {:else}
                    {@render invalidOwnerNotice("the nix-darwin configuration")}
                  {/if}
                </div>

                <p class="text-xs text-fg-secondary">
                  {#if onboardingPreset === "dedicated"}
                    <code class={inlineCodeClass}>preset = "dedicated"</code> runs as a
                    <code class={inlineCodeClass}>launchd</code> daemon with
                    <code class={inlineCodeClass}>alwaysOn = true</code>
                    (<code class={inlineCodeClass}>caffeinate -s -i</code>). For
                    <code class={inlineCodeClass}>preset = "workstation"</code>, omit
                    <code class={inlineCodeClass}>user</code> on nix-darwin.
                  {:else}
                    <code class={inlineCodeClass}>preset = "workstation"</code> runs as a launchd
                    agent on AC power with 80% / 85% disk limits and Nix store GC (omit
                    <code class={inlineCodeClass}>user</code> on nix-darwin). Add
                    <code class={inlineCodeClass}>ownerBudgets</code> to throttle capacity while
                    active and <code class={inlineCodeClass}>owner</code> for non-root
                    <code class={inlineCodeClass}>garimpo-worker-ctl</code> control.
                  {/if}
                </p>

                <details class="rounded-control border border-border-default bg-surface-subtle p-3">
                  <summary
                    class="cursor-pointer font-mono text-xs font-medium text-fg-primary select-none"
                  >
                    Always-on MacBook checklist (pmset &amp; launchctl)
                  </summary>
                  <div class="mt-3 space-y-3 text-xs text-fg-secondary">
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <p>
                        One-time host settings for overnight CI, fuzzing, and mutation jobs on a
                        dedicated MacBook:
                      </p>
                      <CopyButton
                        value={MACOS_ALWAYS_ON_ALL_COMMANDS}
                        label="Copy checklist commands"
                        statusMessage="Always-on MacBook commands copied"
                        errorMessage="Could not copy checklist commands"
                        variant="secondary"
                        size="sm"
                        class="font-mono"
                      />
                    </div>
                    <div class="space-y-1">
                      <p class="font-medium text-fg-primary">
                        1. Keep on AC power and disable idle AC sleep:
                      </p>
                      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                      <pre
                        tabindex="0"
                        role="region"
                        aria-label="macOS AC power and idle sleep commands"
                        class="overflow-x-auto rounded-control border border-border-default
                               bg-canvas p-2.5 font-mono text-xs text-fg-primary"><code
                          >{MACOS_ALWAYS_ON_AC_COMMANDS}</code
                        ></pre>
                    </div>
                    <div class="space-y-1">
                      <p class="font-medium text-fg-primary">
                        2. Optional closed-lid (clamshell) operation without an external display:
                      </p>
                      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                      <pre
                        tabindex="0"
                        role="region"
                        aria-label="macOS closed-lid clamshell command"
                        class="overflow-x-auto rounded-control border border-border-default
                               bg-canvas p-2.5 font-mono text-xs text-fg-primary"><code
                          >{MACOS_ALWAYS_ON_CLAMSHELL_COMMAND}</code
                        ></pre>
                      <p>
                        Applies on battery too; revert before travel with
                        <code class="font-mono text-fg-primary">sudo pmset -a disablesleep 0</code>.
                      </p>
                    </div>
                    <div class="space-y-1">
                      <p class="font-medium text-fg-primary">
                        3. Verify sleep assertions and launchd state:
                      </p>
                      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                      <pre
                        tabindex="0"
                        role="region"
                        aria-label="macOS sleep assertions and launchd verification commands"
                        class="overflow-x-auto rounded-control border border-border-default
                               bg-canvas p-2.5 font-mono text-xs text-fg-primary"><code
                          >{MACOS_ALWAYS_ON_VERIFY_COMMANDS}</code
                        ></pre>
                      <p>
                        Confirm <code class={inlineCodeClass}>PreventSystemSleep</code> and
                        <code class={inlineCodeClass}>PreventUserIdleSystemSleep</code> are held by
                        <code class={inlineCodeClass}>caffeinate</code> while
                        <code class={inlineCodeClass}>org.garimpo.worker</code> is running.
                      </p>
                    </div>
                  </div>
                </details>
              </div>
            </div>
          </div>
        {/if}
      </SurfaceCard>
    </section>
  {/if}

  {#if rowFailure}
    <AlertBanner tone="error">
      {rowFailure.problem}
      {#snippet action()}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={() => {
            const targetId = rowFailureFocusTargetId(rowFailure, data.workers);
            failure = null;
            void focusElementById(targetId);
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
    <SurfaceCard as="div" padding="sm" class="space-y-3">
      <p class="text-sm text-fg-secondary">
        No machines enrolled yet. Pair a machine here or create a pairing token with
        <code class="font-mono text-fg-primary">garimpo admin pairing-token create</code>
        and pass it to <code class="font-mono text-fg-primary">garimpo-worker</code> via
        <code class="font-mono text-fg-primary">--token-file</code>.
      </p>
      {#if !pairingPanelOpen}
        <div>
          <Button
            id="empty-pair-machine-btn"
            type="submit"
            variant="primary"
            size="sm"
            form="machine-controls"
            name="pair"
            disabled={pending !== null}
            aria-expanded="false"
            aria-controls="pairing-panel"
            class="font-mono"
          >
            Pair machine
          </Button>
        </div>
      {/if}
    </SurfaceCard>
  {:else}
    <section aria-label="Fleet capacity summary">
      <SurfaceCard as="div" padding="sm">
        <dl class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
          <div class="space-y-0.5">
            <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">Online</dt>
            <dd
              class={[
                "font-mono text-sm font-semibold tabular-nums",
                fleet.online > 0 ? "text-status-ok-text" : "text-fg-primary",
              ]}
            >
              {fleet.online}
              <span
                class={[
                  "ml-1.5 text-[11px] font-normal",
                  fleet.deployWorkers > 0 ? "text-fg-secondary" : "text-status-warning-text",
                ]}
              >
                ({fleet.deployWorkers} deploy)
              </span>
            </dd>
          </div>
          <div class="space-y-0.5">
            <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">Gated</dt>
            <dd
              class={[
                "font-mono text-sm font-semibold tabular-nums",
                fleet.gated > 0 ? "text-status-warning-text" : "text-fg-primary",
              ]}
            >
              {fleet.gated}
            </dd>
          </div>
          <div class="space-y-0.5">
            <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
              Draining
            </dt>
            <dd
              class={[
                "font-mono text-sm font-semibold tabular-nums",
                fleet.draining > 0 ? "text-status-warning-text" : "text-fg-primary",
              ]}
            >
              {fleet.draining}
            </dd>
          </div>
          <div class="space-y-0.5">
            <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">Paused</dt>
            <dd class="font-mono text-sm font-semibold tabular-nums text-fg-primary">
              {fleet.paused}
            </dd>
          </div>
          <div class="space-y-0.5">
            <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
              Offline
            </dt>
            <dd class="font-mono text-sm font-semibold tabular-nums text-fg-primary">
              {fleet.offline}
            </dd>
          </div>
          <div class="space-y-0.5">
            <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
              Ready / total slots
            </dt>
            <dd class="font-mono text-sm font-semibold tabular-nums text-fg-primary">
              <span class={fleet.readySlots > 0 ? "text-status-ok-text" : "text-fg-primary"}>
                {fleet.readySlots}
              </span>
              <span class="text-fg-muted"> / </span>
              <span>{fleet.totalSlots}</span>
            </dd>
          </div>
        </dl>
      </SurfaceCard>
    </section>

    <DataTable caption="Machines" columns={machineColumns} density="compact" stickyLastColumn>
      {#each data.workers as worker (worker.id)}
        {@const isEditing = activeRow?.kind === "edit" && activeRow.id === worker.id}
        {@const isConfirmingDrain = activeRow?.kind === "drain" && activeRow.id === worker.id}
        {@const isConfirmingRevoke = activeRow?.kind === "revoke" && activeRow.id === worker.id}
        {@const isDetailsOpen = Boolean(expandedDetails[worker.id])}
        {@const busy = pending !== null}
        {@const isRevoked = worker.status === "revoked"}
        {@const isRefuseAll = !isRevoked && isRefuseAllCodeRule(worker.codeRule)}
        {@const heldSlots = formatBlockedCiSlots(worker)}
        {@const headroomSummary = formatWorkerHeadroom(worker.headroom)}
        {@const batchLaneSummary = formatWorkerBatchLane(worker.batchLane)}
        {@const budgetSummary = formatWorkerBudget(worker)}
        {@const budgetBadges = formatWorkerBudgetBadges(worker)}
        {@const budgetLimitSummary = formatWorkerBudgetLimit(worker.budgetLimit)}
        {@const nixDaemonSummary = formatNixDaemonMemory(worker.nixDaemonMemory)}
        <tr
          data-active-worker-row={isEditing || isConfirmingDrain || isConfirmingRevoke || undefined}
          class={[
            "transition-colors hover:bg-surface-subtle",
            (isEditing || isDetailsOpen) && "bg-surface-elevated/40",
          ]}
        >
          <td class="whitespace-nowrap px-3 py-3 align-top">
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

          <td class="px-3 py-3 align-top">
            <div class="inline-flex flex-wrap items-center gap-1.5">
              <StatusBadge
                tone={workerStatusTone(worker.status)}
                label={worker.status}
                size="sm"
                live={false}
              />
              {#if worker.paused}
                <StatusBadge tone="neutral" label="paused" size="sm" live={false} />
              {/if}
              {#if worker.fallback}
                <StatusBadge tone="info" label="fallback" size="sm" live={false} />
              {/if}
              {#if canManage(worker) && !worker.acceptingWork && worker.status !== "gated"}
                <StatusBadge
                  tone={worker.status === "online" ? "warning" : "neutral"}
                  label="not accepting work"
                  size="sm"
                  live={false}
                />
              {/if}
              {#if isRefuseAll}
                <StatusBadge tone="warning" label="accepts nothing yet" size="sm" live={false} />
              {/if}
            </div>
            {#if worker.gate}
              <div class="mt-1 text-xs text-status-warning-text">
                {formatWorkerGateLabel(worker.gate)}
              </div>
            {/if}
          </td>

          <td class="px-3 py-3 align-top">
            <div
              class={[
                "font-mono text-xs tabular-nums",
                headroomSummary.stale
                  ? "text-status-warning-text"
                  : headroomSummary.known
                    ? "text-fg-primary"
                    : "text-fg-muted",
              ]}
            >
              {headroomSummary.primary}
            </div>
            <div class="mt-0.5 font-mono text-[11px] tabular-nums text-fg-secondary">
              {`${worker.maxConcurrency} ${worker.maxConcurrency === 1 ? "slot" : "slots"}`}
            </div>
            {#if budgetBadges.length > 0}
              <div class="mt-1.5 flex flex-wrap items-center gap-1.5">
                {#each budgetBadges as badge (badge.label)}
                  <StatusBadge tone={badge.tone} label={badge.label} size="sm" live={false} />
                {/each}
              </div>
            {/if}
            {#if heldSlots}
              <div class="mt-0.5 text-[11px]">
                <a
                  href={workerScheduleHref(worker.name)}
                  aria-label={`${heldSlots}. View schedule for ${worker.name}`}
                  class="inline-block rounded-sm text-status-warning-text underline
                         decoration-status-warning-border underline-offset-2 transition-colors
                         hover:decoration-2"
                >
                  {heldSlots} <span aria-hidden="true">→</span>
                </a>
              </div>
            {/if}
          </td>

          <td class="px-3 py-3 align-top font-mono text-xs text-fg-secondary">
            {worker.labels.length > 0 ? worker.labels.join(", ") : "—"}
            {#if worker.codeRule}
              <div
                class={[
                  "mt-0.5 text-[11px]",
                  isRefuseAll ? "text-status-warning-text" : "text-fg-muted",
                ]}
              >
                accepts {formatCodeRule(worker.codeRule)}
              </div>
            {/if}
          </td>

          <td
            class="whitespace-nowrap px-3 py-3 align-top text-right font-mono text-xs
                   tabular-nums text-fg-secondary"
          >
            {formatRelativeTime(worker.lastHeartbeatAt)}
            {#if worker.lastHeartbeatAt}
              <div class="text-[11px] text-fg-muted">
                <Timestamp iso={worker.lastHeartbeatAt} />
              </div>
            {/if}
          </td>

          <td class="px-3 py-3 align-top text-right">
            <div class="inline-flex flex-wrap items-center justify-end gap-1.5">
              <Button
                id={`details-btn-${worker.id}`}
                type="button"
                variant="secondary"
                size="sm"
                aria-expanded={isDetailsOpen}
                aria-controls={`details-row-${worker.id}`}
                aria-label={`${isDetailsOpen ? "Hide details" : "Show details"} for ${worker.name}`}
                onclick={() => toggleDetails(worker.id)}
                class="font-mono"
              >
                {isDetailsOpen ? "Hide details" : "Details"}
              </Button>
              {#if !canManage(worker)}
                <span class="font-mono text-[11px] text-fg-muted"
                  >{isRevoked ? "Revoked" : "Unavailable"}</span
                >
              {:else}
                <form
                  method="POST"
                  action="?/togglePause"
                  class="inline"
                  use:enhance={submit({ action: "togglePause", id: worker.id })}
                >
                  <HiddenInput name="workerId" value={worker.id} />
                  <HiddenInput name="paused" value={worker.paused ? "false" : "true"} />
                  <Button
                    id={`pause-btn-${worker.id}`}
                    type="submit"
                    variant="secondary"
                    size="sm"
                    disabled={busy}
                    aria-label={`${worker.paused ? "Resume" : "Pause"} ${worker.name}`}
                    class="font-mono"
                  >
                    {#if pending?.action === "togglePause" && pending.id === worker.id}
                      {worker.paused ? "Resuming…" : "Pausing…"}
                    {:else}
                      {worker.paused ? "Resume" : "Pause"}
                    {/if}
                  </Button>
                </form>

                {#if worker.status === "draining"}
                  <form
                    method="POST"
                    action="?/undrain"
                    class="inline"
                    use:enhance={submit({ action: "undrain", id: worker.id })}
                  >
                    <HiddenInput name="workerId" value={worker.id} />
                    <Button
                      id={`undrain-btn-${worker.id}`}
                      type="submit"
                      variant="secondary"
                      size="sm"
                      disabled={busy}
                      aria-label={`Undrain ${worker.name}`}
                      class="font-mono"
                    >
                      {pending?.action === "undrain" && pending.id === worker.id
                        ? "Undraining…"
                        : "Undrain"}
                    </Button>
                  </form>
                {:else}
                  <Button
                    id={`drain-btn-${worker.id}`}
                    type="submit"
                    variant={isConfirmingDrain ? "warning" : "secondary"}
                    size="sm"
                    form="machine-controls"
                    name={isConfirmingDrain ? "cancel" : "drain"}
                    value={worker.id}
                    disabled={busy}
                    aria-expanded={isConfirmingDrain}
                    aria-controls={`drain-row-${worker.id}`}
                    aria-label={isConfirmingDrain
                      ? `Cancel drain confirmation for ${worker.name}`
                      : `Drain ${worker.name}`}
                    class="font-mono"
                  >
                    {isConfirmingDrain ? "Cancel" : "Drain"}
                  </Button>
                {/if}

                <Button
                  id={`edit-btn-${worker.id}`}
                  type="submit"
                  variant={isEditing ? "warning" : "secondary"}
                  size="sm"
                  form="machine-controls"
                  name={isEditing ? "cancel" : "edit"}
                  value={worker.id}
                  disabled={busy}
                  aria-expanded={isEditing}
                  aria-controls={`edit-row-${worker.id}`}
                  aria-label={isEditing ? `Cancel edit for ${worker.name}` : `Edit ${worker.name}`}
                  class="font-mono"
                >
                  {isEditing ? "Cancel edit" : "Edit"}
                </Button>

                <Button
                  id={`revoke-btn-${worker.id}`}
                  type="submit"
                  variant={isConfirmingRevoke ? "secondary" : "danger"}
                  size="sm"
                  form="machine-controls"
                  name={isConfirmingRevoke ? "cancel" : "revoke"}
                  value={worker.id}
                  disabled={busy}
                  aria-expanded={isConfirmingRevoke}
                  aria-controls={`revoke-row-${worker.id}`}
                  aria-label={isConfirmingRevoke
                    ? `Cancel revoke confirmation for ${worker.name}`
                    : `Revoke ${worker.name}`}
                  class="font-mono"
                >
                  {isConfirmingRevoke ? "Cancel" : "Revoke"}
                </Button>
              {/if}
            </div>
          </td>
        </tr>

        <tr id={`details-row-${worker.id}`} hidden={!isDetailsOpen} class="bg-surface-subtle/60">
          <td colspan={machineColumns.length} class="px-4 py-3.5">
            <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
              <div class="space-y-1">
                <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
                  Gate details
                </div>
                {#if worker.gate}
                  <div class="text-xs text-fg-primary">
                    {formatWorkerGateLabel(worker.gate)}
                    {#if worker.gate.since}
                      <span class="text-fg-secondary">
                        {" "}since <Timestamp iso={worker.gate.since} />
                      </span>
                    {/if}
                  </div>
                  <div class="font-mono text-[11px] wrap-anywhere text-fg-secondary">
                    {worker.gate.reason}
                  </div>
                {:else}
                  <div class="text-xs text-fg-secondary">No active gate</div>
                {/if}
              </div>

              <div class="space-y-1">
                <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
                  Disk and owner headroom
                </div>
                <div class="font-mono text-xs tabular-nums text-fg-primary">
                  {headroomSummary.diskSummary ??
                    (headroomSummary.stale ? "Headroom stale" : "No disk headroom reported")}
                </div>
                {#if headroomSummary.ownerSummary || headroomSummary.reportedSummary}
                  <div class="text-xs text-fg-secondary">
                    {[headroomSummary.ownerSummary, headroomSummary.reportedSummary]
                      .filter(Boolean)
                      .join(", ")}
                  </div>
                {/if}
              </div>

              <div class="space-y-1">
                <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
                  Hardware and budget
                </div>
                <div class="font-mono text-xs tabular-nums text-fg-primary">
                  {`${worker.cpuCores} ${worker.cpuCores === 1 ? "core" : "cores"}`},
                  {formatMib(worker.memoryMib)} RAM, {formatMib(worker.diskFreeMib)} disk free
                </div>
                {#if budgetSummary}
                  <div class="text-xs text-fg-secondary">{budgetSummary}</div>
                {/if}
                {#if budgetLimitSummary}
                  <div class="text-xs text-fg-secondary">{budgetLimitSummary}</div>
                {/if}
                {#if nixDaemonSummary}
                  <div class="text-xs text-fg-secondary">{nixDaemonSummary}</div>
                {/if}
                {#if batchLaneSummary}
                  <div class="text-xs text-fg-secondary">{batchLaneSummary}</div>
                {/if}
              </div>

              <div class="space-y-1">
                <div class="font-mono text-[11px] uppercase tracking-wider text-fg-muted">
                  Capabilities
                </div>
                {#if worker.capabilities.length > 0}
                  <div class="flex flex-wrap items-center gap-1.5 pt-0.5">
                    {#each worker.capabilities as capability (capability)}
                      <span
                        class="rounded-control border border-border-default bg-surface px-2 py-0.5
                               font-mono text-[11px] text-fg-primary"
                      >
                        {capability}
                      </span>
                    {/each}
                  </div>
                {:else}
                  <div class="text-xs text-fg-secondary">None</div>
                {/if}
              </div>
            </div>
          </td>
        </tr>

        {#if isConfirmingDrain}
          <tr data-active-worker-row id={`drain-row-${worker.id}`} class="bg-status-warning-bg">
            <td colspan={machineColumns.length} class="px-4 py-3">
              <form
                method="POST"
                action="?/drain"
                class="flex flex-wrap items-center justify-between gap-3"
                use:enhance={submit({ action: "drain", id: worker.id })}
              >
                <HiddenInput name="workerId" value={worker.id} />
                <p class="text-xs text-fg-primary">
                  <span class="font-medium text-status-warning-text">Drain {worker.name}?</span>
                  Running jobs will finish, and no new jobs will be scheduled until undrained.
                </p>
                <div class="flex flex-wrap items-center gap-2">
                  <Button
                    id={`cancel-drain-${worker.id}`}
                    type="submit"
                    variant="secondary"
                    size="sm"
                    form="machine-controls"
                    name="cancel"
                    disabled={busy}
                    aria-label={`Cancel drain ${worker.name}`}
                    class="font-mono"
                  >
                    Cancel
                  </Button>
                  <Button
                    id={`confirm-drain-${worker.id}`}
                    type="submit"
                    variant="warning"
                    size="sm"
                    disabled={busy}
                    aria-label={`Confirm drain ${worker.name}`}
                    class="font-mono"
                  >
                    {pending?.action === "drain" && pending.id === worker.id
                      ? "Draining…"
                      : "Confirm drain"}
                  </Button>
                </div>
              </form>
            </td>
          </tr>
        {:else if isConfirmingRevoke}
          <tr data-active-worker-row id={`revoke-row-${worker.id}`} class="bg-status-error-bg">
            <td colspan={machineColumns.length} class="px-4 py-3">
              <form
                method="POST"
                action="?/revoke"
                class="flex flex-wrap items-center justify-between gap-3"
                use:enhance={submit({ action: "revoke", id: worker.id })}
              >
                <HiddenInput name="workerId" value={worker.id} />
                <p class="text-xs text-fg-primary">
                  <span class="font-medium text-status-error-text">Revoke {worker.name}?</span>
                  Running jobs will be interrupted, and it needs a new pairing token to rejoin.
                </p>
                <div class="flex flex-wrap items-center gap-2">
                  <Button
                    id={`cancel-revoke-${worker.id}`}
                    type="submit"
                    variant="secondary"
                    size="sm"
                    form="machine-controls"
                    name="cancel"
                    disabled={busy}
                    aria-label={`Cancel revoke ${worker.name}`}
                    class="font-mono"
                  >
                    Cancel
                  </Button>
                  <Button
                    id={`confirm-revoke-${worker.id}`}
                    type="submit"
                    variant="danger"
                    size="sm"
                    disabled={busy}
                    aria-label={`Confirm revoke ${worker.name}`}
                    class="font-mono"
                  >
                    {pending?.action === "revoke" && pending.id === worker.id
                      ? "Revoking…"
                      : "Confirm revoke"}
                  </Button>
                </div>
              </form>
            </td>
          </tr>
        {:else if row?.kind === "edit" && isEditing}
          {@const isOwnerManaged = worker.ownerBudget != null}
          {@const isDeployWorker = pairingWorkerMode(row.labels) === "deploy"}
          {@const effectiveSchedulingMode: SchedulingMode = isDeployWorker
            ? "fixed"
            : row.schedulingMode}
          {@const hasSavedBudget = worker.budget != null}
          {@const schedulingOptions: readonly SegmentedToggleOption<SchedulingMode>[] = [
            { value: "fixed", label: "Fixed slots" },
            {
              value: "budget",
              label: "Budget leasing",
              disabled: isDeployWorker || (isOwnerManaged && !hasSavedBudget),
              title: isDeployWorker ? "Deploy workers cannot use budget leasing" : undefined,
            },
          ]}
          <tr data-active-worker-row class="bg-surface-elevated" id={`edit-row-${worker.id}`}>
            <td colspan={machineColumns.length} class="px-4 py-3">
              {#if !isOwnerManaged && hasSavedBudget}
                <form
                  id={`clear-budget-form-${worker.id}`}
                  method="POST"
                  action="?/clearBudget"
                  hidden
                  use:enhance={submit({ action: "clearBudget", id: worker.id })}
                >
                  <HiddenInput name="workerId" value={worker.id} />
                </form>
              {/if}
              <form
                method="POST"
                action="?/update"
                class="max-w-5xl space-y-3"
                use:enhance={submit({ action: "update", id: worker.id })}
              >
                <HiddenInput name="originalSlots" value={row.originalSlots} />
                <HiddenInput name="originalLabels" value={row.originalLabels} />
                <HiddenInput name="originalCodeRule" value={row.originalCodeRule} />
                <HiddenInput name="originalCodeProjects" value={row.originalCodeProjects} />
                <HiddenInput name="schedulingMode" value={effectiveSchedulingMode} />
                <HiddenInput name="originalSchedulingMode" value={row.originalSchedulingMode} />
                <HiddenInput
                  name="originalBudgetCoresMillicores"
                  value={row.originalBudgetCoresMillicores}
                />
                <HiddenInput name="originalBudgetMemoryMib" value={row.originalBudgetMemoryMib} />
                <HiddenInput name="originalBudgetMaxJobs" value={row.originalBudgetMaxJobs} />
                <HiddenInput
                  name="originalBudgetMemoryFloorMib"
                  value={row.originalBudgetMemoryFloorMib}
                />
                <HiddenInput
                  name="originalFallback"
                  value={row.originalFallback ? "true" : "false"}
                />
                <HiddenInput name="workerId" value={worker.id} />

                <div class="flex flex-wrap items-center justify-between gap-4">
                  <SegmentedToggle
                    id={`edit-scheduling-mode-${worker.id}`}
                    label="Scheduling mode"
                    hideLabel
                    tone="strong"
                    options={schedulingOptions}
                    disabled={busy}
                    value={effectiveSchedulingMode}
                    onchange={(mode) => {
                      if (row?.kind === "edit") {
                        row.schedulingMode = mode;
                      }
                    }}
                  />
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
                        aria-describedby={activeEditErrors?.fieldErrors.maxConcurrency
                          ? `edit-slots-error-${worker.id}`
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
                        aria-describedby={activeEditErrors?.fieldErrors.labels
                          ? `edit-labels-error-${worker.id}`
                          : undefined}
                        class="max-w-64"
                      />
                    </div>
                    <div class="flex items-center gap-2">
                      <label for={`edit-code-rule-${worker.id}`} class={editLabelClass}>
                        Accepts
                      </label>
                      <SelectInput
                        id={`edit-code-rule-${worker.id}`}
                        name="codeRule"
                        size="sm"
                        disabled={busy}
                        bind:value={row.codeRule}
                      >
                        {@render codeRuleOptions()}
                      </SelectInput>
                      {#if row.codeRule === "named-projects"}
                        <TextInput
                          id={`edit-code-projects-${worker.id}`}
                          name="codeProjects"
                          type="text"
                          size="sm"
                          mono
                          placeholder="blank accepts nothing"
                          aria-label={`Projects that ${worker.name} accepts`}
                          disabled={busy}
                          maxlength={CODE_PROJECTS_INPUT_MAX}
                          bind:value={row.codeProjects}
                          aria-invalid={activeEditErrors?.fieldErrors.codeRule ? "true" : undefined}
                          aria-describedby={activeEditErrors?.fieldErrors.codeRule
                            ? `edit-code-rule-error-${worker.id}`
                            : undefined}
                          class="max-w-64"
                        />
                      {/if}
                    </div>
                    <CheckboxInput
                      id={`edit-fallback-${worker.id}`}
                      name="fallback"
                      value="true"
                      label="Fallback worker"
                      description="Prefer for jobs requeued after a lost lease"
                      disabled={busy}
                      bind:checked={row.fallback}
                    />
                  </div>
                </div>

                {#if isOwnerManaged}
                  <div
                    class="space-y-2 rounded-control border border-border-subtle
                           bg-surface-subtle px-3 py-2.5"
                  >
                    <p class="text-xs text-fg-secondary">
                      Budget limits are managed in this workstation's own configuration.
                      {#if isDeployWorker}
                        Deploy workers cannot keep a budget. Remove the owner budgets there, then
                        clear the saved budget here before saving.
                      {:else}
                        You can still switch between fixed slots and budget leasing above.
                      {/if}
                    </p>
                    {#if worker.budget}
                      <dl class="grid grid-cols-2 gap-3 font-mono text-xs sm:grid-cols-4">
                        <div>
                          <dt class="text-[11px] text-fg-muted">Cores (mCPU)</dt>
                          <dd class="mt-0.5 text-fg-primary">{worker.budget.coresMillicores}</dd>
                        </div>
                        <div>
                          <dt class="text-[11px] text-fg-muted">Memory (MiB)</dt>
                          <dd class="mt-0.5 text-fg-primary">{worker.budget.memoryMib}</dd>
                        </div>
                        <div>
                          <dt class="text-[11px] text-fg-muted">Max jobs</dt>
                          <dd class="mt-0.5 text-fg-primary">{worker.budget.maxJobs}</dd>
                        </div>
                        <div>
                          <dt class="text-[11px] text-fg-muted">Memory floor (MiB)</dt>
                          <dd class="mt-0.5 text-fg-primary">{worker.budget.memoryFloorMib}</dd>
                        </div>
                      </dl>
                    {/if}
                  </div>
                {:else}
                  <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
                    <TextInput
                      id={`edit-budget-cores-${worker.id}`}
                      name="budgetCoresMillicores"
                      label="Cores (mCPU)"
                      type="text"
                      size="sm"
                      mono
                      inputmode="numeric"
                      placeholder="12000"
                      disabled={busy || isDeployWorker}
                      bind:value={row.budgetCoresMillicores}
                      aria-invalid={activeEditErrors?.fieldErrors.budgetCoresMillicores
                        ? "true"
                        : undefined}
                      aria-describedby={activeEditErrors?.fieldErrors.budgetCoresMillicores
                        ? `edit-budget-cores-error-${worker.id}`
                        : undefined}
                    />
                    <TextInput
                      id={`edit-budget-memory-${worker.id}`}
                      name="budgetMemoryMib"
                      label="Memory (MiB)"
                      type="text"
                      size="sm"
                      mono
                      inputmode="numeric"
                      placeholder="24576"
                      disabled={busy || isDeployWorker}
                      bind:value={row.budgetMemoryMib}
                      aria-invalid={activeEditErrors?.fieldErrors.budgetMemoryMib
                        ? "true"
                        : undefined}
                      aria-describedby={activeEditErrors?.fieldErrors.budgetMemoryMib
                        ? `edit-budget-memory-error-${worker.id}`
                        : undefined}
                    />
                    <TextInput
                      id={`edit-budget-max-jobs-${worker.id}`}
                      name="budgetMaxJobs"
                      label="Max jobs"
                      type="text"
                      size="sm"
                      mono
                      inputmode="numeric"
                      placeholder="8"
                      disabled={busy || isDeployWorker}
                      bind:value={row.budgetMaxJobs}
                      aria-invalid={activeEditErrors?.fieldErrors.budgetMaxJobs
                        ? "true"
                        : undefined}
                      aria-describedby={activeEditErrors?.fieldErrors.budgetMaxJobs
                        ? `edit-budget-max-jobs-error-${worker.id}`
                        : undefined}
                    />
                    <TextInput
                      id={`edit-budget-floor-${worker.id}`}
                      name="budgetMemoryFloorMib"
                      label="Memory floor (MiB)"
                      type="text"
                      size="sm"
                      mono
                      inputmode="numeric"
                      placeholder="2048"
                      disabled={busy || isDeployWorker}
                      bind:value={row.budgetMemoryFloorMib}
                      aria-invalid={activeEditErrors?.fieldErrors.budgetMemoryFloorMib
                        ? "true"
                        : undefined}
                      aria-describedby={activeEditErrors?.fieldErrors.budgetMemoryFloorMib
                        ? `edit-budget-floor-error-${worker.id}`
                        : undefined}
                    />
                  </div>
                  {#if isDeployWorker}
                    <p class="text-xs text-fg-muted">
                      {#if hasSavedBudget}
                        Deploy workers use fixed slots. Clear the saved budget before saving.
                      {:else}
                        Deploy workers use fixed slots and cannot use budget leasing.
                      {/if}
                    </p>
                  {/if}
                {/if}

                <div
                  class="flex flex-wrap items-center justify-end gap-2 border-t
                         border-border-subtle pt-2.5"
                >
                  {#if !isOwnerManaged && hasSavedBudget}
                    <Button
                      type="submit"
                      variant="secondary"
                      size="sm"
                      form={`clear-budget-form-${worker.id}`}
                      disabled={busy}
                      aria-label={`Clear saved budget for ${worker.name}`}
                      class="font-mono"
                    >
                      {pending?.action === "clearBudget" && pending.id === worker.id
                        ? "Clearing…"
                        : "Clear saved budget"}
                    </Button>
                  {/if}
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    disabled={busy}
                    aria-label={`Save settings for ${worker.name}`}
                    class="font-mono"
                  >
                    {pending?.action === "update" && pending.id === worker.id ? "Saving…" : "Save"}
                  </Button>
                  <Button
                    type="submit"
                    variant="secondary"
                    size="sm"
                    form="machine-controls"
                    name="cancel"
                    formnovalidate
                    disabled={busy}
                    aria-label={`Cancel editing ${worker.name}`}
                    class="font-mono"
                  >
                    Cancel
                  </Button>
                </div>

                {#if activeEditErrors}
                  {@const {
                    labels,
                    maxConcurrency,
                    codeRule,
                    schedulingMode,
                    budgetCoresMillicores,
                    budgetMemoryMib,
                    budgetMaxJobs,
                    budgetMemoryFloorMib,
                  } = activeEditErrors.fieldErrors}
                  {@const hasFieldError = Boolean(
                    maxConcurrency ||
                    labels ||
                    codeRule ||
                    schedulingMode ||
                    budgetCoresMillicores ||
                    budgetMemoryMib ||
                    budgetMaxJobs ||
                    budgetMemoryFloorMib,
                  )}
                  <div role="alert" class="space-y-1 text-xs text-status-error-text">
                    {#if maxConcurrency}
                      <p id={`edit-slots-error-${worker.id}`}>{maxConcurrency}</p>
                    {/if}
                    {#if labels}
                      <p id={`edit-labels-error-${worker.id}`}>{labels}</p>
                    {/if}
                    {#if codeRule}
                      <p id={`edit-code-rule-error-${worker.id}`}>{codeRule}</p>
                    {/if}
                    {#if schedulingMode}
                      <p id={`edit-scheduling-mode-error-${worker.id}`}>{schedulingMode}</p>
                    {/if}
                    {#if budgetCoresMillicores}
                      <p id={`edit-budget-cores-error-${worker.id}`}>{budgetCoresMillicores}</p>
                    {/if}
                    {#if budgetMemoryMib}
                      <p id={`edit-budget-memory-error-${worker.id}`}>{budgetMemoryMib}</p>
                    {/if}
                    {#if budgetMaxJobs}
                      <p id={`edit-budget-max-jobs-error-${worker.id}`}>{budgetMaxJobs}</p>
                    {/if}
                    {#if budgetMemoryFloorMib}
                      <p id={`edit-budget-floor-error-${worker.id}`}>{budgetMemoryFloorMib}</p>
                    {/if}
                    {#if !hasFieldError}
                      <p id={`edit-error-${worker.id}`}>{activeEditErrors.problem}</p>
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

  <section id="publishers" aria-labelledby="publishers-heading" class="space-y-3">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <SectionHeading id="publishers-heading" title="Trusted Nix build publishers" />
      <p class="font-mono text-xs text-fg-secondary">Server-wide trust · Managed via CLI</p>
    </div>

    {#if data.cacheMachinesState.kind === "error"}
      <AlertBanner tone="error">
        Could not list Nix build publishers: {data.cacheMachinesState.problem}
      </AlertBanner>
    {:else}
      {@const inventory = data.cacheMachinesState.inventory}
      {@const publisherSummary = summarizeCacheMachines(inventory.machines)}
      <section aria-label="Nix build publishers summary">
        <SurfaceCard as="div" padding="sm">
          <dl class="grid grid-cols-2 gap-3 tabular-nums sm:grid-cols-4">
            <div class="space-y-0.5">
              <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                Active
              </dt>
              <dd
                class={[
                  "font-mono text-sm font-semibold",
                  publisherSummary.active > 0 ? "text-status-ok-text" : "text-fg-primary",
                ]}
              >
                {publisherSummary.active}
              </dd>
            </div>
            <div class="space-y-0.5">
              <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                Revoked
              </dt>
              <dd
                class={[
                  "font-mono text-sm font-semibold",
                  publisherSummary.revoked > 0 ? "text-status-error-text" : "text-fg-primary",
                ]}
              >
                {publisherSummary.revoked}
              </dd>
            </div>
            <div class="space-y-0.5">
              <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                Capacity
              </dt>
              <dd class="font-mono text-sm font-semibold text-fg-primary">
                {inventory.machines.length} / {inventory.machinesMax}
              </dd>
            </div>
            <div class="space-y-0.5">
              <dt class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                Cache budget
              </dt>
              <dd class="font-mono text-sm font-semibold text-fg-primary">
                {formatBytes(inventory.usedBytes)} / {formatBytes(inventory.maxBytes)}
              </dd>
            </div>
          </dl>
        </SurfaceCard>
      </section>

      {#if inventory.machines.length === 0}
        <SurfaceCard as="div" padding="sm">
          <p class="text-sm text-fg-secondary">
            No trusted Nix build publishers registered yet. Generate a signing key on your
            workstation and register it on the server with
            <code class={inlineCodeClass}>garimpo admin cache machine add</code> below.
          </p>
        </SurfaceCard>
      {:else}
        <DataTable
          caption="Trusted Nix build publishers"
          columns={publisherColumns}
          density="compact"
          stickyLastColumn
        >
          {#each inventory.machines as machine (machine.id)}
            {@const active = machine.revokedAt === null}
            <tr class="transition-colors hover:bg-surface-subtle">
              <td class="whitespace-nowrap px-3 py-3">
                <div
                  class={[
                    "font-mono text-xs font-medium",
                    active ? "text-fg-primary" : "text-fg-secondary",
                  ]}
                >
                  {machine.name}
                </div>
                <div class="font-mono text-[11px] text-fg-muted">{machine.keyName}</div>
              </td>

              <td class="whitespace-nowrap px-3 py-3">
                <StatusBadge
                  tone={active ? "ok" : "error"}
                  label={active ? "active" : "revoked"}
                  size="sm"
                  live={false}
                />
              </td>

              <td class="whitespace-nowrap px-3 py-3">
                <div class="inline-flex items-center gap-2">
                  <code
                    title={machine.publicKey}
                    class={[
                      "rounded-control border border-border-default bg-canvas",
                      "px-2 py-0.5 font-mono text-xs",
                      active ? "text-fg-secondary" : "text-fg-muted",
                    ]}
                  >
                    {formatPublicKeyPreview(machine.publicKey)}
                  </code>
                  <CopyButton
                    value={machine.publicKey}
                    label="Copy key"
                    ariaLabels={{
                      idle: `Copy public key for ${machine.name}`,
                      copied: `Copied public key for ${machine.name}`,
                      failed: `Copy failed for public key for ${machine.name}`,
                    }}
                    statusMessage={`Public key for ${machine.name} copied`}
                    errorMessage={`Could not copy public key for ${machine.name}`}
                    variant="secondary"
                    size="sm"
                    class="font-mono"
                  />
                </div>
              </td>

              <td
                class="whitespace-nowrap px-3 py-3 font-mono text-xs text-fg-secondary tabular-nums"
              >
                <div>
                  {formatRelativeTime(machine.registeredAt)}
                  <span class="text-fg-muted">
                    · <Timestamp iso={machine.registeredAt} />
                  </span>
                </div>
                {#if machine.revokedAt}
                  <div class="mt-0.5 text-[11px] text-status-error-text">
                    Revoked {formatRelativeTime(machine.revokedAt)}
                    · <Timestamp iso={machine.revokedAt} />
                  </div>
                {/if}
              </td>

              <td class="whitespace-nowrap px-3 py-3 text-right">
                <div class="inline-flex flex-wrap items-center justify-end gap-1.5">
                  {#if active}
                    {#if parsedServerUrl.ok}
                      <CopyButton
                        value={buildPublisherPublishCommand(machine.name, parsedServerUrl.value)}
                        label="Copy publish cmd"
                        ariaLabels={{
                          idle: `Copy publish command for ${machine.name}`,
                          copied: `Copied publish command for ${machine.name}`,
                          failed: `Copy failed for publish command for ${machine.name}`,
                        }}
                        statusMessage={`Publish command for ${machine.name} copied`}
                        errorMessage={`Could not copy publish command for ${machine.name}`}
                        variant="secondary"
                        size="sm"
                        class="font-mono"
                      />
                    {/if}
                    <CopyButton
                      value={buildPublisherRevokeCommand(machine.name)}
                      label="Copy revoke cmd"
                      ariaLabels={{
                        idle: `Copy revoke command for ${machine.name}`,
                        copied: `Copied revoke command for ${machine.name}`,
                        failed: `Copy failed for revoke command for ${machine.name}`,
                      }}
                      statusMessage={`Revoke command for ${machine.name} copied`}
                      errorMessage={`Could not copy revoke command for ${machine.name}`}
                      variant="secondary"
                      size="sm"
                      class="font-mono"
                    />
                  {:else}
                    <CopyButton
                      value={buildRevokedPublisherCleanupCommand(machine.keyName)}
                      label="Copy cleanup cmd"
                      ariaLabels={{
                        idle: `Copy worker store cleanup command for ${machine.name}`,
                        copied: `Copied worker store cleanup command for ${machine.name}`,
                        failed: `Copy failed for worker store cleanup command for ${machine.name}`,
                      }}
                      statusMessage={`Cleanup command for ${machine.name} copied`}
                      errorMessage={`Could not copy cleanup command for ${machine.name}`}
                      variant="warning"
                      size="sm"
                      class="font-mono"
                    />
                  {/if}
                </div>
              </td>
            </tr>
          {/each}
        </DataTable>
      {/if}
    {/if}

    <SurfaceCard as="div" padding="none" class="overflow-hidden">
      <details>
        <summary
          class="flex cursor-pointer list-none items-center justify-between gap-3 px-5 py-3.5
                 text-sm font-semibold text-fg-primary transition-colors hover:bg-surface-subtle
                 select-none"
        >
          <span>Register a build publisher (CLI)</span>
          <span class="font-mono text-xs font-normal text-fg-secondary">Setup reference</span>
        </summary>
        <div class="space-y-4 border-t border-border-subtle px-5 py-4">
          <div class="space-y-1.5">
            <label
              for="publisher-server-url"
              class="block font-mono text-[11px] uppercase tracking-wider text-fg-secondary"
            >
              Server URL (plain http:// gRPC)
            </label>
            <TextInput
              id="publisher-server-url"
              name="publisherServerUrl"
              type="text"
              size="sm"
              mono
              bind:value={serverUrl}
              aria-invalid={!parsedServerUrl.ok ? "true" : undefined}
              aria-describedby="publisher-server-url-hint"
              placeholder={DEFAULT_WORKER_SERVER_URL}
            />
          </div>

          {@render serverUrlHint("publisher-server-url-hint")}

          <div class="space-y-1.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                1. Generate a machine signing key (as root on the workstation)
              </span>
              <CopyButton
                value={publisherKeygenCommand}
                label="Copy keygen"
                ariaLabels={{
                  idle: "Copy signing key generation commands",
                  copied: "Copied signing key generation commands",
                  failed: "Copy failed for signing key generation commands",
                }}
                statusMessage="Key generation commands copied"
                errorMessage="Could not copy key generation commands"
                variant="secondary"
                size="sm"
                class="font-mono"
              />
            </div>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <pre
              tabindex="0"
              role="region"
              aria-label="Signing key generation commands"
              class="overflow-x-auto rounded-control border border-border-default bg-canvas
                     p-3 font-mono text-xs text-fg-primary"><code>{publisherKeygenCommand}</code
              ></pre>
          </div>

          <div class="space-y-1.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                2. Sign builds with the key (nix.conf on the workstation)
              </span>
              <CopyButton
                value={publisherDaemonConfig}
                label="Copy nix.conf"
                ariaLabels={{
                  idle: "Copy Nix daemon signing settings",
                  copied: "Copied Nix daemon signing settings",
                  failed: "Copy failed for Nix daemon signing settings",
                }}
                statusMessage="Nix daemon signing settings copied"
                errorMessage="Could not copy Nix daemon signing settings"
                variant="secondary"
                size="sm"
                class="font-mono"
              />
            </div>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <pre
              tabindex="0"
              role="region"
              aria-label="Nix daemon signing settings"
              class="overflow-x-auto rounded-control border border-border-default bg-canvas
                     p-3 font-mono text-xs text-fg-primary"><code>{publisherDaemonConfig}</code
              ></pre>
            <p class="text-xs text-fg-secondary">
              Then restart the Nix daemon. It signs only what it builds from then on. Keep your own
              user out of <code class={inlineCodeClass}>trusted-users</code>: a trusted user can
              make the daemon sign a result that it didn't build.
            </p>
          </div>

          <div class="space-y-1.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                3. Register the public key on the server
              </span>
              <CopyButton
                value={publisherRegisterCommand}
                label="Copy register"
                ariaLabels={{
                  idle: "Copy publisher registration command",
                  copied: "Copied publisher registration command",
                  failed: "Copy failed for publisher registration command",
                }}
                statusMessage="Registration command copied"
                errorMessage="Could not copy registration command"
                variant="secondary"
                size="sm"
                class="font-mono"
              />
            </div>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <pre
              tabindex="0"
              role="region"
              aria-label="Publisher registration command"
              class="overflow-x-auto rounded-control border border-border-default bg-canvas
                     p-3 font-mono text-xs text-fg-primary"><code>{publisherRegisterCommand}</code
              ></pre>
          </div>

          <div class="space-y-1.5">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-mono text-[11px] uppercase tracking-wider text-fg-secondary">
                4. Publish built flake checks from the workstation
              </span>
              {#if publisherSetupPublishCommand}
                <CopyButton
                  value={publisherSetupPublishCommand}
                  label="Copy publish"
                  ariaLabels={{
                    idle: "Copy garimpo-worker publish command",
                    copied: "Copied garimpo-worker publish command",
                    failed: "Copy failed for garimpo-worker publish command",
                  }}
                  statusMessage="Publish command copied"
                  errorMessage="Could not copy publish command"
                  variant="secondary"
                  size="sm"
                  class="font-mono"
                />
              {/if}
            </div>
            {#if publisherSetupPublishCommand}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <pre
                tabindex="0"
                role="region"
                aria-label="garimpo-worker publish command"
                class="overflow-x-auto rounded-control border border-border-default bg-canvas
                       p-3 font-mono text-xs text-fg-primary"><code
                  >{publisherSetupPublishCommand}</code
                ></pre>
            {:else}
              {@render invalidUrlNotice("the publish command")}
            {/if}
          </div>
        </div>
      </details>
    </SurfaceCard>
  </section>
</div>
