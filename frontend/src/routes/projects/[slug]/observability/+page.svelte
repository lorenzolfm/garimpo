<script lang="ts">
  import { enhance } from "$app/forms";
  import { afterNavigate, goto, invalidate, replaceState } from "$app/navigation";
  import { navigating, page } from "$app/state";
  import PerformanceDashboard from "$lib/components/performance/PerformanceDashboard.svelte";
  import {
    AlertBanner,
    Button,
    FormField,
    SectionHeading,
    SelectField,
    StatusBadge,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import {
    COMPARATOR_OPTIONS,
    OBSERVABILITY_WINDOW_SECONDS_DEFAULT,
    OBSERVABILITY_WINDOW_SECONDS_MAX,
    OBSERVABILITY_WINDOW_SECONDS_MIN,
    PROBE_KIND_OPTIONS,
    PROJECT_PROBES_MAX,
    SEVERITY_OPTIONS,
    allowedDatasourcesForKind,
    buildEffectiveLokiSelector,
    defaultDatasourceForKind,
    formatProbeThreshold,
    formatWindowSeconds,
    parseServiceNamesInput,
    severityTone,
    validateProbeDraft,
    type ObservabilityDatasourceUidName,
    type ProjectProbeKindName,
    type ProjectProbeSeverityName,
    type ProjectProbeView,
  } from "$lib/observability";
  import { resolveActiveCheck, windowOptions, type WindowDays } from "$lib/performance";
  import { untrack } from "svelte";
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
    datasourceUid: string;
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
  const readyPerformance = $derived(perfState?.kind === "ready" ? perfState.performance : null);
  const windowDays = $derived(data.windowDays ?? 30);

  let localCheckSelection = $state.raw<{ data: PageData; checkName: string } | null>(null);
  let retryFailure = $state.raw<{ data: PageData; message: string } | null>(null);

  afterNavigate(() => {
    localCheckSelection = null;
    retryFailure = null;
  });

  const serverSelectedCheck = $derived(perfState?.selectedCheck ?? null);
  const selectedCheckName = $derived(
    localCheckSelection !== null && localCheckSelection.data === data
      ? localCheckSelection.checkName
      : serverSelectedCheck,
  );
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
    if (days === windowDays && perfState?.kind === "ready") return;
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
    if (!readyPerformance.checkDurationSeries.some((item) => item.checkName === checkName)) return;
    if (selectedCheckName === checkName) return;
    localCheckSelection = { data, checkName };
    const nextUrl = new URL(page.url.href);
    nextUrl.searchParams.set("check", checkName);
    try {
      replaceState(nextUrl, page.state);
    } catch (caught) {
      console.error("Failed to sync selected check to URL:", caught);
    }
  }

  async function retry(): Promise<void> {
    if (isPending) return;
    retrying = true;
    retryFailure = null;
    try {
      await invalidate("garimpo:project-observability");
    } catch (caught) {
      console.error("Retry observability load failed:", caught);
      const message =
        caught instanceof Error && caught.message.trim().length > 0
          ? caught.message.trim()
          : "Retry request failed.";
      retryFailure = { data, message };
    } finally {
      retrying = false;
    }
  }

  const hasLgtmSection = $derived(data.observability !== undefined || data.probes !== undefined);
  const probes = $derived(data.probes ?? []);
  const canManage = $derived(data.canManage ?? false);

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
  const probeListError = $derived(form && "probeListError" in form ? form.probeListError : null);
  const probeListMessage = $derived(
    form && "probeListMessage" in form ? form.probeListMessage : null,
  );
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

  $effect(() => {
    scopeNamespace = formScopeValues?.namespace ?? data.observability?.namespace ?? "default";
    scopeServiceNames =
      formScopeValues?.serviceNames ?? (data.observability?.serviceNames ?? []).join(", ");
    scopeLokiSelector = formScopeValues?.lokiSelector ?? data.observability?.lokiSelector ?? "";
    scopeTempoService = formScopeValues?.tempoService ?? data.observability?.tempoService ?? "";
    scopeEnabled = formScopeValues?.enabled ?? data.observability?.enabled ?? true;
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
  let probeDatasource = $state<ObservabilityDatasourceUidName>(
    untrack(
      () =>
        (formProbeValues?.datasourceUid as ObservabilityDatasourceUidName | undefined) ?? "mimir",
    ),
  );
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
    probeDatasource = formProbeValues.datasourceUid as ObservabilityDatasourceUidName;
    probeQuery = formProbeValues.query;
    probeComparator = formProbeValues.thresholdComparator;
    probeThresholdValue = formProbeValues.thresholdValue;
    probeWindowSeconds = formProbeValues.windowSeconds;
    probeSeverity = formProbeValues.severity as ProjectProbeSeverityName;
    probeEnabled = formProbeValues.enabled;
  });

  const allowedDatasources = $derived(allowedDatasourcesForKind(probeKind));
  const probeValidation = $derived(
    validateProbeDraft({
      name: probeName,
      kind: probeKind,
      datasourceUid: probeDatasource,
      query: probeQuery,
      thresholdComparator: probeKind === "logs" ? "" : probeComparator,
      thresholdValue: probeKind === "logs" ? "" : probeThresholdValue,
      windowSeconds: probeWindowSeconds,
      severity: probeSeverity,
      enabled: probeEnabled,
    }),
  );

  function handleKindChange() {
    const allowed = allowedDatasourcesForKind(probeKind);
    if (!allowed.includes(probeDatasource)) {
      probeDatasource = defaultDatasourceForKind(probeKind);
    }
    if (probeKind === "logs") {
      probeComparator = "";
      probeThresholdValue = "";
    }
  }

  function startEditProbe(probe: ProjectProbeView) {
    editingProbeId = probe.publicId;
    probeName = probe.name;
    probeKind = probe.kind;
    probeDatasource = probe.datasourceUid;
    probeQuery = probe.query;
    probeComparator = probe.threshold ? probe.threshold.comparator : "";
    probeThresholdValue = probe.threshold ? String(probe.threshold.value) : "";
    probeWindowSeconds = String(probe.windowSeconds);
    probeSeverity = probe.severity;
    probeEnabled = probe.enabled;
  }

  function resetProbeForm() {
    editingProbeId = "";
    probeName = "";
    probeKind = "metrics";
    probeDatasource = "mimir";
    probeQuery = "";
    probeComparator = "";
    probeThresholdValue = "";
    probeWindowSeconds = String(OBSERVABILITY_WINDOW_SECONDS_DEFAULT);
    probeSeverity = "warning";
    probeEnabled = true;
  }
</script>

<div class="space-y-8">
  {#if perfState !== undefined}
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

          <div
            class="inline-flex rounded-control border border-border-default bg-surface p-0.5
                   font-mono text-xs"
            role="group"
            aria-label="Time window"
          >
            {#each windowOptions() as days (days)}
              <button
                type="button"
                onclick={() => selectWindow(days)}
                aria-pressed={windowDays === days}
                class={`rounded px-2.5 py-1 transition-colors ${
                  windowDays === days
                    ? "bg-accent text-canvas font-semibold"
                    : "text-fg-secondary hover:text-fg-primary"
                }`}
              >
                {days}d
              </button>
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
          <button
            type="button"
            onclick={retry}
            aria-disabled={isPending}
            class="shrink-0 self-start rounded-control border border-border-default
                   bg-surface-elevated px-3 py-1.5 text-xs font-medium text-fg-primary
                   transition-colors hover:border-border-strong hover:bg-surface
                   aria-disabled:cursor-wait aria-disabled:opacity-70 sm:self-auto"
          >
            {retrying ? "Retrying…" : "Retry"}
          </button>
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
  {/if}

  {#if hasLgtmSection}
    <div class="space-y-6">
      {#if !canManage}
        <AlertBanner tone="status" title="Read-only view">
          <a href="/login" class="font-medium text-accent underline hover:text-accent-hover"
            >Sign in</a
          >
          to edit this project's Loki, Mimir, and Tempo observability scope or manage probes.
        </AlertBanner>
      {/if}

      <SurfaceCard as="section" class="space-y-5" ariaLabelledby="scope-heading">
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="space-y-1">
            <SectionHeading id="scope-heading" level="h2" title="Runtime LGTM Scope" />
            <p class="text-xs text-fg-secondary">
              Configure the Kubernetes namespace, service names, optional Loki selector override,
              and Tempo service name that route telemetry findings to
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
        {/if}

        <form method="POST" action="?/saveScope" use:enhance class="space-y-4">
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
            <label class="inline-flex items-center gap-2 text-sm text-fg-primary">
              <input
                type="checkbox"
                name="enabled"
                disabled={!canManage}
                bind:checked={scopeEnabled}
                class="h-4 w-4 rounded border-border-default bg-canvas accent-accent"
              />
              <span>Enable observability scope and DB probes for {data.project.slug}</span>
            </label>

            {#if canManage}
              <Button type="submit" variant="primary" size="sm">Save scope</Button>
            {/if}
          </div>
        </form>
      </SurfaceCard>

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
              findings and Stitch-Loop insights.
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
            yet. Add a Mimir metric probe, Loki log probe, or Tempo trace probe below.
          </p>
        {:else}
          <div class="overflow-x-auto">
            <table class="w-full border-collapse text-left text-xs">
              <thead>
                <tr
                  class="border-b border-border-default text-[11px] uppercase tracking-wider
                         text-fg-secondary"
                >
                  <th scope="col" class="px-3 py-2 font-semibold">Probe</th>
                  <th scope="col" class="px-3 py-2 font-semibold">Signal</th>
                  <th scope="col" class="px-3 py-2 font-semibold">Query</th>
                  <th scope="col" class="px-3 py-2 font-semibold">Threshold / Window</th>
                  <th scope="col" class="px-3 py-2 font-semibold">Severity</th>
                  <th scope="col" class="px-3 py-2 font-semibold">Status</th>
                  {#if canManage}
                    <th scope="col" class="px-3 py-2 text-right font-semibold">Actions</th>
                  {/if}
                </tr>
              </thead>
              <tbody class="divide-y divide-border-default">
                {#each probes as probe (probe.publicId)}
                  <tr class="align-top hover:bg-surface-subtle/50">
                    <td class="px-3 py-2.5 font-mono font-semibold text-fg-primary">
                      {probe.name}
                    </td>
                    <td class="px-3 py-2.5 whitespace-nowrap">
                      <span class="font-mono text-fg-primary">{probe.kind}</span>
                      <span class="text-fg-muted"> / </span>
                      <span class="font-mono text-fg-secondary">{probe.datasourceUid}</span>
                    </td>
                    <td class="max-w-md px-3 py-2.5">
                      <code class="block break-all font-mono text-[11px] text-fg-secondary">
                        {probe.query}
                      </code>
                    </td>
                    <td class="px-3 py-2.5 whitespace-nowrap font-mono text-fg-primary">
                      <div>{formatProbeThreshold(probe.threshold)}</div>
                      <div class="text-[11px] text-fg-secondary">
                        {formatWindowSeconds(probe.windowSeconds)}
                      </div>
                    </td>
                    <td class="px-3 py-2.5 whitespace-nowrap">
                      <StatusBadge
                        tone={severityTone(probe.severity)}
                        label={probe.severity}
                        live={false}
                        size="sm"
                      />
                    </td>
                    <td class="px-3 py-2.5 whitespace-nowrap">
                      <StatusBadge
                        tone={probe.enabled ? "ok" : "neutral"}
                        label={probe.enabled ? "Active" : "Paused"}
                        live={false}
                        size="sm"
                      />
                    </td>
                    {#if canManage}
                      <td class="px-3 py-2.5 text-right whitespace-nowrap">
                        <div class="inline-flex items-center gap-1.5">
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            onclick={() => startEditProbe(probe)}
                          >
                            Edit
                          </Button>
                          <form method="POST" action="?/toggleProbe" use:enhance class="inline">
                            <input type="hidden" name="probePublicId" value={probe.publicId} />
                            <input
                              type="hidden"
                              name="enabled"
                              value={probe.enabled ? "false" : "true"}
                            />
                            <Button type="submit" variant="secondary" size="sm">
                              {probe.enabled ? "Pause" : "Enable"}
                            </Button>
                          </form>
                          <form method="POST" action="?/deleteProbe" use:enhance class="inline">
                            <input type="hidden" name="probePublicId" value={probe.publicId} />
                            <Button type="submit" variant="destructive" size="sm">Delete</Button>
                          </form>
                        </div>
                      </td>
                    {/if}
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </SurfaceCard>

      <SurfaceCard as="section" class="space-y-5" ariaLabelledby="probe-editor-heading">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="space-y-1">
            <SectionHeading
              id="probe-editor-heading"
              level="h2"
              title={editingProbeId ? "Edit Probe" : "Add Probe"}
            />
            <p class="text-xs text-fg-secondary">
              Validate and preview your probe definition before persisting to Postgres.
            </p>
          </div>
          {#if editingProbeId}
            <Button type="button" variant="secondary" size="sm" onclick={resetProbeForm}>
              Cancel editing
            </Button>
          {/if}
        </div>

        {#if probeError}
          <AlertBanner tone="error">{probeError}</AlertBanner>
        {:else if probeSavedMessage}
          <AlertBanner tone="ok">{probeSavedMessage}</AlertBanner>
        {/if}

        <form method="POST" action="?/saveProbe" use:enhance class="space-y-4">
          <input type="hidden" name="probePublicId" value={editingProbeId} />

          <div class="grid grid-cols-1 gap-4 md:grid-cols-3">
            <FormField for="probe-name" label="Probe Name">
              <TextInput
                id="probe-name"
                name="name"
                mono
                required
                placeholder="http-5xx-rate"
                disabled={!canManage}
                bind:value={probeName}
              />
            </FormField>

            <FormField for="probe-kind" label="Kind">
              <SelectField
                id="probe-kind"
                name="kind"
                disabled={!canManage}
                bind:value={probeKind}
                onchange={handleKindChange}
              >
                {#each PROBE_KIND_OPTIONS as kindOption (kindOption)}
                  <option value={kindOption}>{kindOption}</option>
                {/each}
              </SelectField>
            </FormField>

            <FormField for="probe-datasource" label="Datasource UID">
              <SelectField
                id="probe-datasource"
                name="datasourceUid"
                disabled={!canManage}
                bind:value={probeDatasource}
              >
                {#each allowedDatasources as dsOption (dsOption)}
                  <option value={dsOption}>{dsOption}</option>
                {/each}
              </SelectField>
            </FormField>
          </div>

          <FormField for="probe-query" label="Query (PromQL / LogQL / TraceQL)">
            <textarea
              id="probe-query"
              name="query"
              rows="4"
              required
              disabled={!canManage}
              bind:value={probeQuery}
              placeholder={probeKind === "logs"
                ? scopeLokiPreview
                : probeKind === "traces"
                  ? `{ resource.service.name = "${scopeTempoService || data.project.slug}" && ` +
                    "status = error }"
                  : `sum(rate(http_requests_total{namespace="${scopeNamespace || "default"}", ` +
                    'status=~"5.."}[5m]))'}
              class="w-full rounded-control border border-border-default bg-canvas px-3.5 py-2.5
                     font-mono text-xs text-fg-primary placeholder:text-fg-muted transition-colors
                     focus:border-accent/60 disabled:cursor-not-allowed disabled:opacity-60"
            ></textarea>
          </FormField>

          <div class="grid grid-cols-1 gap-4 md:grid-cols-4">
            <FormField for="probe-comparator" label="Threshold Comparator">
              <SelectField
                id="probe-comparator"
                name="thresholdComparator"
                disabled={!canManage || probeKind === "logs"}
                bind:value={probeComparator}
              >
                <option value="">None (default)</option>
                {#each COMPARATOR_OPTIONS as comp (comp.value)}
                  <option value={comp.value}>{comp.label}</option>
                {/each}
              </SelectField>
            </FormField>

            <FormField for="probe-threshold-value" label="Threshold Value">
              <TextInput
                id="probe-threshold-value"
                name="thresholdValue"
                mono
                placeholder={probeKind === "logs" ? "N/A for logs" : "0.05"}
                disabled={!canManage || probeKind === "logs"}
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
                bind:value={probeWindowSeconds}
              />
            </FormField>

            <FormField for="probe-severity" label="Severity">
              <SelectField
                id="probe-severity"
                name="severity"
                disabled={!canManage}
                bind:value={probeSeverity}
              >
                {#each SEVERITY_OPTIONS as sev (sev)}
                  <option value={sev}>{sev}</option>
                {/each}
              </SelectField>
            </FormField>
          </div>

          <div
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
              <ul class="list-disc space-y-1 pl-5 text-amber-200">
                {#each probeValidation.errors as issue (issue)}
                  <li>{issue}</li>
                {/each}
              </ul>
            {/if}
          </div>

          <div class="flex flex-wrap items-center justify-between gap-3">
            <label class="inline-flex items-center gap-2 text-sm text-fg-primary">
              <input
                type="checkbox"
                name="enabled"
                disabled={!canManage}
                bind:checked={probeEnabled}
                class="h-4 w-4 rounded border-border-default bg-canvas accent-accent"
              />
              <span>Enable probe immediately</span>
            </label>

            {#if canManage}
              <Button type="submit" variant="primary" size="sm">
                {editingProbeId ? "Update probe" : "Save probe"}
              </Button>
            {/if}
          </div>
        </form>
      </SurfaceCard>
    </div>
  {/if}
</div>
