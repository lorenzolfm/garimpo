<script lang="ts">
  import { enhance, type SubmitFunction } from "$app/forms";
  import { afterNavigate, goto, invalidate, replaceState } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import AnalysisPanel from "$lib/components/analyses/AnalysisPanel.svelte";
  import PerformanceDashboard from "$lib/components/performance/PerformanceDashboard.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CheckboxInput from "$lib/components/ui/CheckboxInput.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import FormField from "$lib/components/ui/FormField.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import TextareaInput from "$lib/components/ui/TextareaInput.svelte";
  import {
    COMPARATOR_OPTIONS,
    OBSERVABILITY_WINDOW_SECONDS_DEFAULT,
    OBSERVABILITY_WINDOW_SECONDS_MAX,
    OBSERVABILITY_WINDOW_SECONDS_MIN,
    PROBE_KIND_OPTIONS,
    PROJECT_PROBES_MAX,
    SEVERITY_OPTIONS,
    buildEffectiveLokiSelector,
    canSubmitObservabilityMutation,
    feedLabel,
    feedsForKind,
    formatProbeThreshold,
    formatWindowSeconds,
    missingSetupStep,
    parseServiceNamesInput,
    validateProbeDraft,
    type ObservabilityInPlaceMutation,
    type ProbeFeedView,
    type ProjectProbeKindName,
    type ProjectProbeSeverityName,
    type ProjectProbeView,
  } from "$lib/observability";
  import { captureDeleteFocusNeighbors, deleteFocusCandidateIds } from "$lib/list-focus";
  import SeverityLabel from "$lib/components/inbox/SeverityLabel.svelte";
  import { itemHref, severityLabel } from "$lib/inbox";
  import {
    PROJECT_OBSERVABILITY_DEPENDENCY,
    resolveActiveCheck,
    runRetryInvalidation,
    syncSelectedCheckQuery,
    windowOptions,
    type WindowDays,
  } from "$lib/performance";
  import { tick, untrack } from "svelte";
  import type { PageData, PageProps } from "./$types";

  interface ScopeFormValues {
    namespace: string;
    serviceNames: string;
    lokiSelector: string;
    tempoService: string;
    enabled: boolean;
  }

  interface ProbeFormValues {
    probePublicId: string;
    name: string;
    kind: string;
    feedPublicId: string;
    query: string;
    thresholdComparator: string;
    thresholdValue: string;
    windowSeconds: string;
    severity: string;
    enabled: boolean;
  }

  let { data, form }: PageProps = $props();

  const slug = $derived(data.project.slug);
  const perfState = $derived(data.state);
  const readyPerformance = $derived(perfState.kind === "ready" ? perfState.performance : null);
  const windowDays = $derived(data.windowDays);

  let localCheckSelection = $state<string | null>(null);
  let retryFailure = $state.raw<{ data: PageData; message: string } | null>(null);
  let confirmDeleteProbeId = $state<string | null>(null);

  type PendingPageMutation =
    "suggestScope" | "saveScope" | "saveProbe" | "toggleProbe" | "deleteProbe";
  let pendingMutation = $state<PendingPageMutation | null>(null);
  let activeMutationToken = 0;

  afterNavigate(() => {
    localCheckSelection = null;
    retryFailure = null;
    confirmDeleteProbeId = null;
    activeMutationToken += 1;
    pendingMutation = null;
  });

  const serverSelectedCheck = $derived(perfState.selectedCheck);
  const selectedCheckName = $derived(localCheckSelection ?? serverSelectedCheck);
  const activeCheck = $derived(
    readyPerformance
      ? resolveActiveCheck(readyPerformance.checkDurationSeries, selectedCheckName)
      : null,
  );

  let retrying = $state(false);
  const isPending = $derived(
    navigating.to?.route.id === "/projects/[slug]/observability" || retrying,
  );

  function selectWindow(days: WindowDays): void {
    if (days === windowDays && perfState.kind === "ready") return;
    const params = new URLSearchParams();
    params.set("days", String(days));
    const check = activeCheck?.checkName ?? selectedCheckName;
    if (check !== null) params.set("check", check);
    void goto(`/projects/${encodeURIComponent(slug)}/observability?${params.toString()}`).catch(
      (caught) => {
        console.error("Observability navigation failed:", caught);
      },
    );
  }

  function selectCheck(checkName: string): void {
    if (readyPerformance === null) return;
    syncSelectedCheckQuery({
      checkName,
      checkDurationSeries: readyPerformance.checkDurationSeries,
      selectedCheckName,
      currentUrl: page.url,
      pageState: page.state,
      onSelect: (nextCheck) => {
        localCheckSelection = nextCheck;
      },
      replaceState,
    });
  }

  async function retry(): Promise<void> {
    const attemptData = data;
    await runRetryInvalidation({
      isPending,
      dependency: PROJECT_OBSERVABILITY_DEPENDENCY,
      invalidate,
      setRetrying: (value) => {
        retrying = value;
      },
      clearFailure: () => {
        retryFailure = null;
      },
      onFailure: (message) => {
        if (data === attemptData) {
          retryFailure = { data: attemptData, message };
        }
      },
    });
  }

  function submitInPlace(action: ObservabilityInPlaceMutation): SubmitFunction {
    return ({ cancel }) => {
      if (!canSubmitObservabilityMutation(action, pendingMutation, probeValidation.valid)) {
        cancel();
        return;
      }
      const token = ++activeMutationToken;
      const submittedSlug = slug;
      pendingMutation = action;
      return async ({ update }) => {
        try {
          if (token !== activeMutationToken || slug !== submittedSlug) {
            return;
          }
          await update({ navigate: false });
        } finally {
          if (token === activeMutationToken && pendingMutation === action) {
            pendingMutation = null;
          }
        }
      };
    };
  }

  const probes = $derived(data.probes);
  const canManage = $derived(data.canManage);

  const formScopeValues = $derived.by((): ScopeFormValues | null => {
    if (!form || !("scopeValues" in form) || !form.scopeValues) {
      return null;
    }
    return form.scopeValues as ScopeFormValues;
  });
  const formProbeValues = $derived.by((): ProbeFormValues | null => {
    if (!form || !("probeValues" in form) || !form.probeValues) {
      return null;
    }
    return form.probeValues as ProbeFormValues;
  });
  const scopeError = $derived(form && "scopeError" in form ? form.scopeError : null);
  const scopeSavedMessage = $derived(
    form && "scopeSaved" in form && form.scopeSaved && "scopeMessage" in form
      ? form.scopeMessage
      : null,
  );
  const scopeSuggestion = $derived(form && "scopeSuggestion" in form ? form.scopeSuggestion : null);
  const probeListError = $derived(form && "probeListError" in form ? form.probeListError : null);
  const probeListMessage = $derived(
    form && "probeListMessage" in form ? form.probeListMessage : null,
  );
  const analysisError = $derived(form && "analysisError" in form ? form.analysisError : null);
  const analysisMessage = $derived(form && "analysisMessage" in form ? form.analysisMessage : null);
  const createdInsight = $derived(form && "created" in form && form.created ? form.created : null);
  const probeReview = $derived(form && "review" in form ? (form.review ?? null) : null);
  const probeError = $derived(form && "probeError" in form ? form.probeError : null);
  const probeSavedMessage = $derived(
    form && "probeSaved" in form && form.probeSaved && "probeMessage" in form
      ? form.probeMessage
      : null,
  );

  let scopeNamespace = $state(
    untrack(() => formScopeValues?.namespace ?? data.observability?.namespace ?? "default"),
  );
  let scopeServiceNames = $state(
    untrack(
      () => formScopeValues?.serviceNames ?? (data.observability?.serviceNames ?? []).join(", "),
    ),
  );
  let scopeLokiSelector = $state(
    untrack(() => formScopeValues?.lokiSelector ?? data.observability?.lokiSelector ?? ""),
  );
  let scopeTempoService = $state(
    untrack(() => formScopeValues?.tempoService ?? data.observability?.tempoService ?? ""),
  );
  let scopeEnabled = $state(
    untrack(() => formScopeValues?.enabled ?? data.observability?.enabled ?? true),
  );

  function applyScopeValues(values: ScopeFormValues | null): void {
    const saved = data.observability;
    scopeNamespace = values?.namespace ?? saved?.namespace ?? "default";
    scopeServiceNames = values?.serviceNames ?? (saved?.serviceNames ?? []).join(", ");
    scopeLokiSelector = values?.lokiSelector ?? saved?.lokiSelector ?? "";
    scopeTempoService = values?.tempoService ?? saved?.tempoService ?? "";
    scopeEnabled = values?.enabled ?? saved?.enabled ?? true;
  }

  const savedScopeKey = $derived(JSON.stringify([slug, data.observability]));

  $effect(() => {
    void savedScopeKey;
    untrack(() => applyScopeValues(null));
  });

  $effect(() => {
    const submitted = formScopeValues;
    const saved = form && "scopeSaved" in form;
    if (submitted === null && !saved) return;
    untrack(() => applyScopeValues(submitted));
  });

  const parsedScopeServices = $derived(parseServiceNamesInput(scopeServiceNames));
  const scopeLokiPreview = $derived(
    buildEffectiveLokiSelector(
      scopeNamespace,
      parsedScopeServices.error === null ? parsedScopeServices.names : [],
      scopeLokiSelector,
    ),
  );

  let editingProbeId = $state(untrack(() => formProbeValues?.probePublicId ?? ""));
  let probeName = $state(untrack(() => formProbeValues?.name ?? ""));
  let probeKind = $state<ProjectProbeKindName>(
    untrack(() => (formProbeValues?.kind as ProjectProbeKindName | undefined) ?? "metrics"),
  );
  let chosenFeedId = $state(untrack(() => formProbeValues?.feedPublicId ?? ""));
  let probeQuery = $state(untrack(() => formProbeValues?.query ?? ""));
  let probeComparator = $state(untrack(() => formProbeValues?.thresholdComparator ?? ""));
  let probeThresholdValue = $state(untrack(() => formProbeValues?.thresholdValue ?? ""));
  let probeWindowSeconds = $state(
    untrack(() => formProbeValues?.windowSeconds ?? String(OBSERVABILITY_WINDOW_SECONDS_DEFAULT)),
  );
  let probeSeverity = $state<ProjectProbeSeverityName>(
    untrack(() => (formProbeValues?.severity as ProjectProbeSeverityName | undefined) ?? "warning"),
  );
  let probeEnabled = $state(untrack(() => formProbeValues?.enabled ?? true));

  $effect(() => {
    if (form && "probeSaved" in form && form.probeSaved) {
      resetProbeForm();
      return;
    }
    if (!formProbeValues) {
      return;
    }
    editingProbeId = formProbeValues.probePublicId;
    probeName = formProbeValues.name;
    probeKind = formProbeValues.kind as ProjectProbeKindName;
    chosenFeedId = formProbeValues.feedPublicId;
    probeQuery = formProbeValues.query;
    probeComparator = formProbeValues.thresholdComparator;
    probeThresholdValue = formProbeValues.thresholdValue;
    probeWindowSeconds = formProbeValues.windowSeconds;
    probeSeverity = formProbeValues.severity as ProjectProbeSeverityName;
    probeEnabled = formProbeValues.enabled;
  });

  const savedFeed = $derived<ProbeFeedView | null>(
    data.probes.find((probe) => probe.publicId === editingProbeId)?.feed ?? null,
  );
  const probeFeeds = $derived(feedsForKind(probeKind, data.feeds, savedFeed));
  const probeFeed = $derived(
    probeFeeds.find((feed) => feed.publicId === chosenFeedId) ?? probeFeeds[0] ?? null,
  );
  const serviceFeeds = $derived([
    ...feedsForKind("logs", data.feeds),
    ...feedsForKind("metrics", data.feeds),
  ]);
  const traceFeeds = $derived(data.feeds.filter((feed) => feed.usable && feed.type === "tempo"));
  const missingStep = $derived(
    missingSetupStep({
      dataSources: data.dataSources,
      mapped: data.observability !== null,
      probes: data.probes.length,
    }),
  );
  const probeValidation = $derived(
    validateProbeDraft({
      name: probeName,
      kind: probeKind,
      feed: probeFeed,
      query: probeQuery,
      thresholdComparator: probeKind === "logs" ? "" : probeComparator,
      thresholdValue: probeKind === "logs" ? "" : probeThresholdValue,
      windowSeconds: probeWindowSeconds,
      severity: probeSeverity,
      enabled: probeEnabled,
    }),
  );

  function handleKindChange() {
    if (probeKind === "logs") {
      probeComparator = "";
      probeThresholdValue = "";
    }
  }

  const probeColumns: DataTableColumns = $derived(
    canManage
      ? [
          { label: "Probe" },
          { label: "Signal" },
          { label: "Query" },
          { label: "Threshold / Window" },
          { label: "Priority" },
          { label: "Status" },
          { label: "Actions", align: "right" },
        ]
      : [
          { label: "Probe" },
          { label: "Signal" },
          { label: "Query" },
          { label: "Threshold / Window" },
          { label: "Priority" },
          { label: "Status" },
        ],
  );

  async function openDeleteProbe(probePublicId: string) {
    confirmDeleteProbeId = probePublicId;
    await tick();
    if (confirmDeleteProbeId !== probePublicId || typeof document === "undefined") {
      return;
    }
    document.getElementById(`keep-probe-${probePublicId}`)?.focus();
  }

  async function closeDeleteProbe(probePublicId: string) {
    if (confirmDeleteProbeId !== probePublicId) {
      return;
    }
    confirmDeleteProbeId = null;
    await tick();
    if (confirmDeleteProbeId !== null || typeof document === "undefined") {
      return;
    }
    document.getElementById(`delete-probe-trigger-${probePublicId}`)?.focus();
  }

  function toggleDeleteProbe(probePublicId: string) {
    if (confirmDeleteProbeId === probePublicId) {
      void closeDeleteProbe(probePublicId);
    } else {
      void openDeleteProbe(probePublicId);
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      confirmDeleteProbeId === null ||
      pendingMutation !== null ||
      event.key !== "Escape" ||
      event.isComposing ||
      event.defaultPrevented
    ) {
      return;
    }
    const probeId = confirmDeleteProbeId;
    const row = document.getElementById(`delete-probe-${probeId}`);
    const trigger = document.getElementById(`delete-probe-trigger-${probeId}`);
    const active = document.activeElement;
    if (row?.contains(active) || active === trigger) {
      event.preventDefault();
      void closeDeleteProbe(probeId);
    }
  }

  async function focusProbeEditor() {
    await tick();
    if (typeof document === "undefined" || typeof window === "undefined") {
      return;
    }
    const prefersReducedMotion =
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    document.getElementById("probe-editor")?.scrollIntoView({
      behavior: prefersReducedMotion ? "auto" : "smooth",
      block: "start",
    });
    const nameInput = document.getElementById("probe-name");
    if (nameInput instanceof HTMLInputElement) {
      nameInput.focus({ preventScroll: true });
    }
  }

  async function startEditProbe(probe: ProjectProbeView) {
    if (pendingMutation !== null) {
      return;
    }
    confirmDeleteProbeId = null;
    editingProbeId = probe.publicId;
    probeName = probe.name;
    probeKind = probe.kind;
    chosenFeedId = probe.feed.publicId;
    probeQuery = probe.query;
    probeComparator = probe.threshold ? probe.threshold.comparator : "";
    probeThresholdValue = probe.threshold ? String(probe.threshold.value) : "";
    probeWindowSeconds = String(probe.windowSeconds);
    probeSeverity = probe.severity;
    probeEnabled = probe.enabled;
    await focusProbeEditor();
  }

  function resetProbeForm() {
    editingProbeId = "";
    probeName = "";
    probeKind = "metrics";
    chosenFeedId = "";
    probeQuery = "";
    probeComparator = "";
    probeThresholdValue = "";
    probeWindowSeconds = String(OBSERVABILITY_WINDOW_SECONDS_DEFAULT);
    probeSeverity = "warning";
    probeEnabled = true;
  }

  async function cancelEditProbe() {
    if (pendingMutation !== null) {
      return;
    }
    const editedId = editingProbeId;
    const token = activeMutationToken;
    const currentSlug = slug;
    resetProbeForm();
    if (!editedId) {
      return;
    }
    await tick();
    if (
      typeof document === "undefined" ||
      token !== activeMutationToken ||
      slug !== currentSlug ||
      editingProbeId !== "" ||
      !canManage
    ) {
      return;
    }
    const trigger = document.getElementById(`edit-probe-trigger-${editedId}`);
    if (trigger) {
      trigger.focus();
      return;
    }
    document.getElementById("probe-name")?.focus();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-8">
  <section class="space-y-8" aria-busy={isPending}>
    <div class="flex flex-wrap items-end justify-between gap-4">
      <div>
        <h2 class="text-lg font-semibold tracking-tight text-fg-primary">Observability</h2>
        <p class="mt-1 text-sm text-fg-secondary">
          CI latency, queue wait, machine utilisation, failure split, flaky checks, and tracked
          insights for <span class="font-mono text-fg-primary">{slug}</span>.
        </p>
      </div>

      <div class="flex flex-wrap items-center gap-3">
        <span
          role="status"
          aria-live="polite"
          class={isPending ? "font-mono text-xs text-fg-muted" : "sr-only"}
        >
          {isPending ? "Updating…" : ""}
        </span>

        <div class="inline-flex gap-1" role="group" aria-label="Time window">
          {#each windowOptions() as days (days)}
            <Button
              type="button"
              variant="secondary"
              size="sm"
              onclick={() => selectWindow(days)}
              aria-pressed={windowDays === days}
              class="font-mono aria-pressed:border-fg-primary aria-pressed:bg-surface-elevated
                     aria-pressed:font-semibold"
            >
              {days}d
            </Button>
          {/each}
        </div>
      </div>
    </div>

    {#if perfState.kind === "performance_error"}
      {@const activeProblem =
        retryFailure !== null && retryFailure.data === data
          ? retryFailure.message
          : perfState.problem}
      <div
        role="alert"
        class="flex flex-col gap-3 rounded-card border border-status-error-border
                 bg-status-error-bg px-5 py-3.5 sm:flex-row sm:items-center sm:justify-between"
      >
        <p class="text-sm text-status-error-text">
          Could not load performance data: {activeProblem}
        </p>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={retry}
          aria-disabled={isPending}
          class="shrink-0 self-start aria-disabled:cursor-wait aria-disabled:opacity-70
                 sm:self-auto"
        >
          {retrying ? "Retrying…" : "Retry"}
        </Button>
      </div>
    {:else}
      <PerformanceDashboard
        performance={perfState.performance}
        {activeCheck}
        {isPending}
        onSelectCheck={selectCheck}
      />
    {/if}
  </section>

  <div class="space-y-6">
    {#if !canManage}
      <AlertBanner tone="status" title="Read-only view">
        <a href="/login" class="font-medium text-fg-primary underline hover:decoration-2">Sign in</a
        >
        to edit this project's Loki, Prometheus, and Tempo observability scope or manage probes.
      </AlertBanner>
    {/if}

    {#if data.feedsProblem}
      <AlertBanner tone="error" title="The data sources didn't load"
        >{data.feedsProblem}</AlertBanner
      >
    {/if}

    {#if missingStep === "data-source"}
      <AlertBanner tone="status" title="Step 1 of 3: no data source is connected">
        Probes read a Grafana.
        <a href="/data-sources" class="font-medium text-fg-primary underline hover:decoration-2">
          Connect one under Data sources
        </a>
        first.
      </AlertBanner>
    {:else if missingStep === "mapping"}
      <AlertBanner tone="status" title="Step 2 of 3: no mapping yet">
        No services are mapped to {data.project.slug}. Fill in the scope below, or choose a feed and
        let garimpo suggest one, then save it.
      </AlertBanner>
    {:else if missingStep === "probe"}
      <AlertBanner tone="status" title="Step 3 of 3: no probes yet">
        The scope is saved. Add a probe below, and the next Sentinel sweep runs it.
      </AlertBanner>
    {/if}

    <SurfaceCard as="section" class="space-y-5" ariaLabelledby="scope-heading">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="space-y-1">
          <SectionHeading id="scope-heading" level="h2" title="Runtime LGTM Scope" />
          <p class="text-xs text-fg-secondary">
            Configure the Kubernetes namespace, service names, optional Loki selector override, and
            Tempo service name that route telemetry findings to
            <span class="font-mono">{data.project.slug}</span>.
          </p>
        </div>
        {#if data.observability}
          <StatusBadge
            tone={data.observability.enabled ? "ok" : "neutral"}
            label={data.observability.enabled ? "Enabled" : "Paused"}
            live={false}
            size="sm"
          />
        {:else}
          <StatusBadge tone="neutral" label="Not configured" live={false} size="sm" />
        {/if}
      </div>

      {#if scopeError}
        <AlertBanner tone="error">{scopeError}</AlertBanner>
      {:else if scopeSavedMessage}
        <AlertBanner tone="ok">{scopeSavedMessage}</AlertBanner>
      {:else if scopeSuggestion}
        <AlertBanner tone="status">{scopeSuggestion}</AlertBanner>
      {/if}

      {#if canManage && serviceFeeds.length + traceFeeds.length > 0}
        <form
          method="POST"
          action="?/suggestScope"
          use:enhance={submitInPlace("suggestScope")}
          class="grid grid-cols-1 items-end gap-4 rounded-control border border-border-default
                 bg-canvas px-3.5 py-3 md:grid-cols-3"
        >
          <FormField for="suggest-service-feed" label="Services and namespace from">
            <SelectInput id="suggest-service-feed" name="serviceFeed" size="sm">
              {#each serviceFeeds as feed (feed.publicId)}
                <option value={feed.publicId}>{feedLabel(feed)}</option>
              {/each}
              <option value="">None</option>
            </SelectInput>
          </FormField>
          <FormField for="suggest-trace-feed" label="Tempo service from">
            <SelectInput id="suggest-trace-feed" name="traceFeed" size="sm">
              {#each traceFeeds as feed (feed.publicId)}
                <option value={feed.publicId}>{feedLabel(feed)}</option>
              {/each}
              <option value="">None</option>
            </SelectInput>
          </FormField>
          <Button type="submit" variant="secondary" size="sm" disabled={pendingMutation !== null}>
            {pendingMutation === "suggestScope" ? "Suggesting..." : "Suggest scope"}
          </Button>
        </form>
      {/if}

      <form
        method="POST"
        action="?/saveScope"
        use:enhance={submitInPlace("saveScope")}
        class="space-y-4"
      >
        <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
          <FormField for="obs-namespace" label="Kubernetes Namespace">
            <TextInput
              id="obs-namespace"
              name="namespace"
              mono
              required
              placeholder="default"
              disabled={!canManage}
              bind:value={scopeNamespace}
            />
          </FormField>

          <FormField for="obs-tempo-service" label="Tempo Service (optional)">
            <TextInput
              id="obs-tempo-service"
              name="tempoService"
              mono
              placeholder={data.project.slug}
              disabled={!canManage}
              bind:value={scopeTempoService}
            />
          </FormField>

          <FormField for="obs-service-names" label="Service Names (comma or newline separated)">
            <TextInput
              id="obs-service-names"
              name="serviceNames"
              mono
              placeholder={`${data.project.slug}, ${data.project.slug}-web`}
              disabled={!canManage}
              bind:value={scopeServiceNames}
            />
          </FormField>

          <FormField for="obs-loki-selector" label="Loki Selector Override (optional)">
            <TextInput
              id="obs-loki-selector"
              name="lokiSelector"
              mono
              placeholder={`{namespace="${scopeNamespace || "default"}"}`}
              disabled={!canManage}
              bind:value={scopeLokiSelector}
            />
          </FormField>
        </div>

        {#if parsedScopeServices.error}
          <AlertBanner tone="warning">{parsedScopeServices.error}</AlertBanner>
        {/if}

        <div class="rounded-control border border-border-default bg-canvas px-3.5 py-2.5 text-xs">
          <span class="font-semibold uppercase tracking-wider text-fg-secondary">
            Effective Loki Selector Preview:
          </span>
          <code class="ml-2 font-mono text-fg-primary">{scopeLokiPreview}</code>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3">
          <CheckboxInput
            name="enabled"
            disabled={!canManage}
            bind:checked={scopeEnabled}
            label={`Enable observability scope and DB probes for ${data.project.slug}`}
          />

          {#if canManage}
            <Button type="submit" variant="primary" size="sm" disabled={pendingMutation !== null}>
              {pendingMutation === "saveScope" ? "Saving..." : "Save scope"}
            </Button>
          {/if}
        </div>
      </form>
    </SurfaceCard>

    {#if createdInsight}
      <AlertBanner tone="ok" title="Insight added">
        {#snippet action()}
          <Button
            href={itemHref({ kind: "insight", id: createdInsight.id })}
            variant="secondary"
            size="sm"
          >
            Open the insight →
          </Button>
        {/snippet}
        <p class="text-xs text-fg-secondary">
          Created <span class="font-mono text-fg-primary">{createdInsight.title}</span> for
          <span class="font-mono text-fg-primary">{slug}</span>.
        </p>
      </AlertBanner>
    {/if}

    {#if canManage}
      <AnalysisPanel
        slug={data.project.slug}
        analysis={data.analysis}
        problem={data.analysisProblem}
        error={analysisError ?? null}
        message={analysisMessage ?? null}
        mapped={data.observability?.enabled ?? false}
        review={probeReview}
      />
    {/if}

    <SurfaceCard as="section" class="space-y-4" ariaLabelledby="probes-heading">
      <div class="flex flex-wrap items-baseline justify-between gap-2">
        <div class="space-y-1">
          <SectionHeading
            id="probes-heading"
            level="h2"
            title={`Configured Probes (${probes.length}/${PROJECT_PROBES_MAX})`}
          />
          <p class="text-xs text-fg-secondary">
            Active probes run during Sentinel sweeps and feed directly into {data.project.slug}
            findings and insights.
          </p>
        </div>
      </div>

      {#if probeListError}
        <AlertBanner tone="error">{probeListError}</AlertBanner>
      {:else if probeListMessage}
        <AlertBanner tone="ok">{probeListMessage}</AlertBanner>
      {/if}

      {#if probes.length === 0}
        <p
          class="rounded-control border border-border-default bg-canvas px-4 py-6 text-sm
                   text-fg-secondary"
        >
          No observability probes configured for
          <span class="font-mono">{data.project.slug}</span>
          yet. {missingStep === "data-source"
            ? "They need a connected data source first."
            : "Add a metric, log, or trace probe below."}
        </p>
      {:else}
        <DataTable
          caption={`Configured observability probes for ${data.project.slug}`}
          columns={probeColumns}
          density="compact"
          stickyLastColumn={canManage}
        >
          {#each probes as probe (probe.publicId)}
            {@const isConfirmingDelete = confirmDeleteProbeId === probe.publicId}
            {@const deletePanelId = `delete-probe-${probe.publicId}`}
            <tr class="align-top text-xs hover:bg-surface-subtle/50">
              <td class="px-4 py-3 font-mono font-semibold text-fg-primary">
                {probe.name}
              </td>
              <td class="px-4 py-3 whitespace-nowrap">
                <span class="font-mono text-fg-primary">{probe.kind}</span>
                <span class="text-fg-muted"> / </span>
                <span class="font-mono text-fg-secondary">{probe.feed.uid}</span>
                <div class="text-[11px] text-fg-secondary">
                  {probe.feed.dataSourceName}{probe.feed.usable ? "" : " · not in use"}
                </div>
              </td>
              <td class="max-w-md px-4 py-3">
                <code class="block break-all font-mono text-[11px] text-fg-secondary">
                  {probe.query}
                </code>
              </td>
              <td class="px-4 py-3 whitespace-nowrap font-mono text-fg-primary">
                <div>{formatProbeThreshold(probe.threshold)}</div>
                <div class="text-[11px] text-fg-secondary">
                  {formatWindowSeconds(probe.windowSeconds)}
                </div>
              </td>
              <td class="px-4 py-3 whitespace-nowrap">
                <SeverityLabel severity={probe.severity} />
              </td>
              <td class="px-4 py-3 whitespace-nowrap">
                <StatusBadge
                  tone={probe.enabled ? "ok" : "neutral"}
                  label={probe.enabled ? "Active" : "Paused"}
                  live={false}
                  size="sm"
                />
              </td>
              {#if canManage}
                <td class="px-4 py-3 text-right whitespace-nowrap">
                  <div class="inline-flex items-center gap-1.5">
                    <Button
                      id={`edit-probe-trigger-${probe.publicId}`}
                      type="button"
                      variant="secondary"
                      size="sm"
                      aria-label={`Edit probe ${probe.name}`}
                      disabled={pendingMutation !== null}
                      onclick={() => void startEditProbe(probe)}
                    >
                      Edit
                    </Button>
                    <form
                      method="POST"
                      action="?/toggleProbe"
                      class="inline"
                      use:enhance={({ cancel }) => {
                        if (pendingMutation !== null) {
                          cancel();
                          return;
                        }
                        const token = ++activeMutationToken;
                        const submittedSlug = slug;
                        pendingMutation = "toggleProbe";
                        const toggledId = probe.publicId;
                        const nextEnabled = !probe.enabled;
                        return async ({ result, update }) => {
                          try {
                            if (token !== activeMutationToken || slug !== submittedSlug) {
                              return;
                            }
                            await update({ reset: false, navigate: false });
                            if (
                              token === activeMutationToken &&
                              slug === submittedSlug &&
                              result.type === "success" &&
                              editingProbeId === toggledId
                            ) {
                              probeEnabled = nextEnabled;
                            }
                          } finally {
                            if (
                              token === activeMutationToken &&
                              pendingMutation === "toggleProbe"
                            ) {
                              pendingMutation = null;
                            }
                          }
                        };
                      }}
                    >
                      <HiddenInput name="probePublicId" value={probe.publicId} />
                      <HiddenInput name="enabled" value={probe.enabled ? "false" : "true"} />
                      <Button
                        type="submit"
                        variant="secondary"
                        size="sm"
                        aria-label={probe.enabled
                          ? `Pause probe ${probe.name}`
                          : `Enable probe ${probe.name}`}
                        disabled={pendingMutation !== null}
                      >
                        {probe.enabled ? "Pause" : "Enable"}
                      </Button>
                    </form>
                    <Button
                      id={`delete-probe-trigger-${probe.publicId}`}
                      type="button"
                      variant={isConfirmingDelete ? "secondary" : "danger"}
                      size="sm"
                      aria-expanded={isConfirmingDelete}
                      aria-controls={deletePanelId}
                      aria-label={isConfirmingDelete
                        ? `Cancel deleting probe ${probe.name}`
                        : `Delete probe ${probe.name}`}
                      disabled={pendingMutation !== null}
                      onclick={() => toggleDeleteProbe(probe.publicId)}
                    >
                      {isConfirmingDelete ? "Cancel" : "Delete"}
                    </Button>
                  </div>
                </td>
              {/if}
            </tr>
            {#if canManage && isConfirmingDelete}
              <tr id={deletePanelId} class="bg-status-error-bg/40">
                <td colspan={probeColumns.length} class="px-4 py-3">
                  <form
                    method="POST"
                    action="?/deleteProbe"
                    class="flex flex-wrap items-center justify-between gap-3"
                    use:enhance={({ cancel }) => {
                      if (pendingMutation !== null) {
                        cancel();
                        return;
                      }
                      const token = ++activeMutationToken;
                      const submittedSlug = slug;
                      pendingMutation = "deleteProbe";
                      const deletingId = probe.publicId;
                      const neighbors = captureDeleteFocusNeighbors(
                        probes.map((item) => item.publicId),
                        deletingId,
                      );
                      return async ({ result, update }) => {
                        try {
                          if (token !== activeMutationToken || slug !== submittedSlug) {
                            return;
                          }
                          await update({ reset: false, navigate: false });
                          if (
                            token === activeMutationToken &&
                            slug === submittedSlug &&
                            result.type === "success" &&
                            editingProbeId === deletingId
                          ) {
                            resetProbeForm();
                          }
                        } finally {
                          if (token === activeMutationToken) {
                            if (confirmDeleteProbeId === deletingId) {
                              confirmDeleteProbeId = null;
                            }
                            if (pendingMutation === "deleteProbe") {
                              pendingMutation = null;
                            }
                          }
                        }
                        if (
                          result.type === "redirect" ||
                          token !== activeMutationToken ||
                          slug !== submittedSlug
                        ) {
                          return;
                        }
                        await tick();
                        if (
                          typeof document === "undefined" ||
                          token !== activeMutationToken ||
                          slug !== submittedSlug ||
                          pendingMutation !== null ||
                          confirmDeleteProbeId !== null ||
                          !canManage
                        ) {
                          return;
                        }
                        const candidateIds = deleteFocusCandidateIds(
                          neighbors,
                          result.type === "success" ? "deleted" : "retained",
                          probes[0]?.publicId ?? null,
                        );
                        for (const candidateId of candidateIds) {
                          const trigger = document.getElementById(
                            `delete-probe-trigger-${candidateId}`,
                          );
                          if (trigger) {
                            trigger.focus();
                            return;
                          }
                        }
                        document.getElementById("probe-name")?.focus();
                      };
                    }}
                  >
                    <HiddenInput name="probePublicId" value={probe.publicId} />
                    <p class="text-xs text-fg-primary">
                      Permanently delete
                      <code class="font-mono font-semibold">{probe.name}</code>? Sentinel sweeps
                      will stop evaluating this probe.
                    </p>
                    <div class="flex flex-wrap items-center gap-2">
                      <Button
                        id={`keep-probe-${probe.publicId}`}
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={pendingMutation !== null}
                        onclick={() => void closeDeleteProbe(probe.publicId)}
                      >
                        Keep probe
                      </Button>
                      <Button
                        type="submit"
                        variant="danger"
                        size="sm"
                        disabled={pendingMutation !== null}
                      >
                        {pendingMutation === "deleteProbe" ? "Deleting..." : "Confirm delete"}
                      </Button>
                    </div>
                  </form>
                </td>
              </tr>
            {/if}
          {/each}
        </DataTable>
      {/if}
    </SurfaceCard>

    <SurfaceCard
      as="section"
      id="probe-editor"
      class="space-y-5"
      ariaLabelledby="probe-editor-heading"
    >
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="space-y-1">
          <SectionHeading
            id="probe-editor-heading"
            level="h2"
            title={editingProbeId ? "Edit Probe" : "Add Probe"}
          />
          <p class="text-xs text-fg-secondary">
            Validate and preview your probe definition before saving.
          </p>
        </div>
        {#if editingProbeId}
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={pendingMutation !== null}
            onclick={() => void cancelEditProbe()}
          >
            Cancel editing
          </Button>
        {/if}
      </div>

      {#if probeError}
        <AlertBanner tone="error">{probeError}</AlertBanner>
      {:else if probeSavedMessage}
        <AlertBanner tone="ok">{probeSavedMessage}</AlertBanner>
      {/if}

      <form
        method="POST"
        action="?/saveProbe"
        use:enhance={submitInPlace("saveProbe")}
        class="space-y-4"
      >
        <HiddenInput name="probePublicId" value={editingProbeId} />

        <div class="grid grid-cols-1 gap-4 md:grid-cols-3">
          <FormField for="probe-name" label="Probe Name">
            <TextInput
              id="probe-name"
              name="name"
              mono
              required
              placeholder="http-5xx-rate"
              disabled={!canManage}
              aria-describedby="probe-validation-summary"
              bind:value={probeName}
            />
          </FormField>

          <FormField for="probe-kind" label="Kind">
            <SelectInput
              id="probe-kind"
              name="kind"
              disabled={!canManage}
              aria-describedby="probe-validation-summary"
              bind:value={probeKind}
              onchange={handleKindChange}
            >
              {#each PROBE_KIND_OPTIONS as kindOption (kindOption)}
                <option value={kindOption}>{kindOption}</option>
              {/each}
            </SelectInput>
          </FormField>

          <FormField for="probe-feed" label="Feed">
            <SelectInput
              id="probe-feed"
              name="feedPublicId"
              disabled={!canManage || probeFeeds.length === 0}
              aria-describedby="probe-validation-summary"
              bind:value={() => probeFeed?.publicId ?? "", (value) => (chosenFeedId = value)}
            >
              {#each probeFeeds as feed (feed.publicId)}
                <option value={feed.publicId}>{feedLabel(feed)}</option>
              {:else}
                <option value="">No connected feed fits</option>
              {/each}
            </SelectInput>
          </FormField>
        </div>

        <FormField for="probe-query" label="Query (PromQL / LogQL / TraceQL)">
          <TextareaInput
            id="probe-query"
            name="query"
            rows={4}
            mono
            required
            disabled={!canManage}
            aria-describedby="probe-validation-summary"
            bind:value={probeQuery}
            placeholder={probeKind === "logs"
              ? scopeLokiPreview
              : probeKind === "traces"
                ? `{ resource.service.name = "${scopeTempoService || data.project.slug}" && ` +
                  "status = error }"
                : `sum(rate(http_requests_total{namespace="${scopeNamespace || "default"}", ` +
                  'status=~"5.."}[5m]))'}
          />
        </FormField>

        <div class="grid grid-cols-1 gap-4 md:grid-cols-4">
          <FormField for="probe-comparator" label="Threshold Comparator">
            <SelectInput
              id="probe-comparator"
              name="thresholdComparator"
              disabled={!canManage || probeKind === "logs"}
              aria-describedby="probe-validation-summary"
              bind:value={probeComparator}
            >
              <option value="">None (default)</option>
              {#each COMPARATOR_OPTIONS as comp (comp.value)}
                <option value={comp.value}>{comp.label}</option>
              {/each}
            </SelectInput>
          </FormField>

          <FormField for="probe-threshold-value" label="Threshold Value">
            <TextInput
              id="probe-threshold-value"
              name="thresholdValue"
              mono
              placeholder={probeKind === "logs" ? "N/A for logs" : "0.05"}
              disabled={!canManage || probeKind === "logs"}
              aria-describedby="probe-validation-summary"
              bind:value={probeThresholdValue}
            />
          </FormField>

          <FormField
            for="probe-window-seconds"
            label={`Window Seconds (${OBSERVABILITY_WINDOW_SECONDS_MIN}..` +
              `${OBSERVABILITY_WINDOW_SECONDS_MAX})`}
          >
            <TextInput
              id="probe-window-seconds"
              name="windowSeconds"
              mono
              required
              placeholder="3600"
              disabled={!canManage}
              aria-describedby="probe-validation-summary"
              bind:value={probeWindowSeconds}
            />
          </FormField>

          <FormField for="probe-severity" label="Priority">
            <SelectInput
              id="probe-severity"
              name="severity"
              disabled={!canManage}
              aria-describedby="probe-validation-summary"
              bind:value={probeSeverity}
            >
              {#each SEVERITY_OPTIONS as sev (sev)}
                <option value={sev}>{severityLabel(sev)}</option>
              {/each}
            </SelectInput>
          </FormField>
        </div>

        <div
          id="probe-validation-summary"
          role="status"
          aria-live="polite"
          class="space-y-2 rounded-control border border-border-default bg-canvas px-3.5 py-3
                   text-xs"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-semibold uppercase tracking-wider text-fg-secondary">
              Probe Preview &amp; Validation
            </span>
            <StatusBadge
              tone={probeValidation.valid ? "ok" : "warning"}
              label={probeValidation.valid ? "Valid" : "Needs attention"}
              live={false}
              size="sm"
            />
          </div>
          <p class="font-mono text-fg-primary">{probeValidation.summary}</p>
          {#if !probeValidation.valid}
            <ul class="list-disc space-y-1 pl-5 text-status-warning-text">
              {#each probeValidation.errors as issue (issue)}
                <li>{issue}</li>
              {/each}
            </ul>
          {/if}
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3">
          <CheckboxInput
            name="enabled"
            disabled={!canManage}
            bind:checked={probeEnabled}
            label="Enable probe immediately"
          />

          {#if canManage}
            <Button
              type="submit"
              variant="primary"
              size="sm"
              disabled={!canSubmitObservabilityMutation(
                "saveProbe",
                pendingMutation,
                probeValidation.valid,
              )}
            >
              {#if pendingMutation === "saveProbe"}
                {editingProbeId ? "Updating..." : "Saving..."}
              {:else}
                {editingProbeId ? "Update probe" : "Save probe"}
              {/if}
            </Button>
          {/if}
        </div>
      </form>
    </SurfaceCard>
  </div>
</div>
