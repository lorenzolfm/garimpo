<script lang="ts">
  import { enhance } from "$app/forms";
  import { untrack } from "svelte";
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
  import type { PageProps } from "./$types";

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

<div class="space-y-6">
  {#if !data.canManage}
    <AlertBanner tone="status" title="Read-only view">
      <a href="/login" class="font-medium text-accent underline hover:text-accent-hover">Sign in</a>
      to edit this project's Loki, Mimir, and Tempo observability scope or manage probes.
    </AlertBanner>
  {/if}

  <SurfaceCard as="section" class="space-y-5" ariaLabelledby="scope-heading">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="space-y-1">
        <SectionHeading id="scope-heading" level="h2" title="Runtime LGTM Scope" />
        <p class="text-xs text-fg-secondary">
          Configure the Kubernetes namespace, service names, optional Loki selector override, and
          Tempo service name that route telemetry findings to <span class="font-mono"
            >{data.project.slug}</span
          >.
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

    {#if form?.scopeError}
      <AlertBanner tone="error">{form.scopeError}</AlertBanner>
    {:else if form?.scopeSaved && form?.scopeMessage}
      <AlertBanner tone="ok">{form.scopeMessage}</AlertBanner>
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
            disabled={!data.canManage}
            bind:value={scopeNamespace}
          />
        </FormField>

        <FormField for="obs-tempo-service" label="Tempo Service (optional)">
          <TextInput
            id="obs-tempo-service"
            name="tempoService"
            mono
            placeholder={data.project.slug}
            disabled={!data.canManage}
            bind:value={scopeTempoService}
          />
        </FormField>

        <FormField for="obs-service-names" label="Service Names (comma or newline separated)">
          <TextInput
            id="obs-service-names"
            name="serviceNames"
            mono
            placeholder={`${data.project.slug}, ${data.project.slug}-web`}
            disabled={!data.canManage}
            bind:value={scopeServiceNames}
          />
        </FormField>

        <FormField for="obs-loki-selector" label="Loki Selector Override (optional)">
          <TextInput
            id="obs-loki-selector"
            name="lokiSelector"
            mono
            placeholder={`{namespace="${scopeNamespace || "default"}"}`}
            disabled={!data.canManage}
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
            disabled={!data.canManage}
            bind:checked={scopeEnabled}
            class="h-4 w-4 rounded border-border-default bg-canvas accent-accent"
          />
          <span>Enable observability scope and DB probes for {data.project.slug}</span>
        </label>

        {#if data.canManage}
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
          title={`Configured Probes (${data.probes.length}/${PROJECT_PROBES_MAX})`}
        />
        <p class="text-xs text-fg-secondary">
          Active probes run during Sentinel sweeps and feed directly into {data.project.slug}
          findings and Stitch-Loop insights.
        </p>
      </div>
    </div>

    {#if form?.probeListError}
      <AlertBanner tone="error">{form.probeListError}</AlertBanner>
    {:else if form?.probeListMessage}
      <AlertBanner tone="ok">{form.probeListMessage}</AlertBanner>
    {/if}

    {#if data.probes.length === 0}
      <p
        class="rounded-control border border-border-default bg-canvas px-4 py-6 text-sm
               text-fg-secondary"
      >
        No observability probes configured for <span class="font-mono">{data.project.slug}</span>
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
              {#if data.canManage}
                <th scope="col" class="px-3 py-2 text-right font-semibold">Actions</th>
              {/if}
            </tr>
          </thead>
          <tbody class="divide-y divide-border-default">
            {#each data.probes as probe (probe.publicId)}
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
                {#if data.canManage}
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

    {#if form?.probeError}
      <AlertBanner tone="error">{form.probeError}</AlertBanner>
    {:else if form?.probeSaved && form?.probeMessage}
      <AlertBanner tone="ok">{form.probeMessage}</AlertBanner>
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
            disabled={!data.canManage}
            bind:value={probeName}
          />
        </FormField>

        <FormField for="probe-kind" label="Kind">
          <SelectField
            id="probe-kind"
            name="kind"
            disabled={!data.canManage}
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
            disabled={!data.canManage}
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
          disabled={!data.canManage}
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
            disabled={!data.canManage || probeKind === "logs"}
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
            disabled={!data.canManage || probeKind === "logs"}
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
            disabled={!data.canManage}
            bind:value={probeWindowSeconds}
          />
        </FormField>

        <FormField for="probe-severity" label="Severity">
          <SelectField
            id="probe-severity"
            name="severity"
            disabled={!data.canManage}
            bind:value={probeSeverity}
          >
            {#each SEVERITY_OPTIONS as sev (sev)}
              <option value={sev}>{sev}</option>
            {/each}
          </SelectField>
        </FormField>
      </div>

      <div
        class="space-y-2 rounded-control border border-border-default bg-canvas px-3.5 py-3 text-xs"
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
            disabled={!data.canManage}
            bind:checked={probeEnabled}
            class="h-4 w-4 rounded border-border-default bg-canvas accent-accent"
          />
          <span>Enable probe immediately</span>
        </label>

        {#if data.canManage}
          <Button type="submit" variant="primary" size="sm">
            {editingProbeId ? "Update probe" : "Save probe"}
          </Button>
        {/if}
      </div>
    </form>
  </SurfaceCard>
</div>
