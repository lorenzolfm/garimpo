<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import FormField from "$lib/components/ui/FormField.svelte";
  import HiddenInput from "$lib/components/ui/HiddenInput.svelte";
  import PageHeader from "$lib/components/ui/PageHeader.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import {
    CHECK_OUTCOMES,
    DATA_SOURCES_MAX,
    FEED_TYPE_LABELS,
    isProblemShownInline,
    panelContainerId,
    panelFocusTargetId,
    panelTriggerId,
    shouldClosePanelOnEscape,
    type ConnectFormValues,
    type DataSourcePanel,
    type DataSourcePanelKind,
    type DataSourceProblemTarget,
  } from "$lib/data-sources";
  import { tick } from "svelte";
  import type { PageProps, SubmitFunction } from "./$types";

  let { data, form }: PageProps = $props();

  let panel = $state<DataSourcePanel>({ kind: "none" });
  let pending = $state<string | null>(null);
  let dismissedForm = $state<PageProps["form"]>(null);

  const activeForm = $derived(form === dismissedForm ? null : form);
  const connectProblem = $derived(
    activeForm && "connectProblem" in activeForm ? (activeForm.connectProblem ?? null) : null,
  );
  const problem = $derived(
    activeForm && "problem" in activeForm ? (activeForm.problem ?? null) : null,
  );
  const problemTarget = $derived<DataSourceProblemTarget | null>(
    activeForm && "problemTarget" in activeForm ? (activeForm.problemTarget ?? null) : null,
  );
  const sourcePublicIds = $derived(data.sources.map((source) => source.publicId));
  const problemShownInline = $derived(
    isProblemShownInline({
      problem,
      target: problemTarget,
      panel,
      sourcePublicIds,
    }),
  );
  const message = $derived(
    activeForm && "message" in activeForm ? (activeForm.message ?? null) : null,
  );
  const values = $derived<ConnectFormValues>(
    form && "values" in form && form.values
      ? form.values
      : { name: "", baseUrl: "", transport: "https" },
  );
  const atLimit = $derived(data.sources.length >= DATA_SOURCES_MAX);

  function dismissInlineProblem() {
    if (problemShownInline) {
      dismissedForm = form;
    }
  }

  function focusFallback() {
    if (typeof document === "undefined") {
      return;
    }
    const first = data.sources[0];
    const firstAction = first
      ? document.getElementById(`source-card-${first.publicId}`)?.querySelector("button")
      : null;
    (firstAction ?? document.getElementById("connect-name"))?.focus();
  }

  async function openPanel(kind: DataSourcePanelKind, publicId: string) {
    if (pending !== null) {
      return;
    }
    dismissInlineProblem();
    panel = { kind, publicId };
    await tick();
    if (!isOpen(kind, publicId) || typeof document === "undefined") {
      return;
    }
    document.getElementById(panelFocusTargetId(kind, publicId))?.focus();
  }

  async function closePanel(kind: DataSourcePanelKind, publicId: string) {
    if (pending !== null || !isOpen(kind, publicId)) {
      return;
    }
    dismissInlineProblem();
    panel = { kind: "none" };
    await tick();
    if (panel.kind !== "none" || typeof document === "undefined") {
      return;
    }
    const trigger = document.getElementById(panelTriggerId(kind, publicId));
    if (trigger) {
      trigger.focus();
    } else {
      focusFallback();
    }
  }

  function toggle(kind: DataSourcePanelKind, publicId: string) {
    if (pending !== null) {
      return;
    }
    if (isOpen(kind, publicId)) {
      void closePanel(kind, publicId);
    } else {
      void openPanel(kind, publicId);
    }
  }

  function isOpen(kind: DataSourcePanelKind, publicId: string): boolean {
    return panel.kind === kind && panel.publicId === publicId;
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (panel.kind === "none" || typeof document === "undefined") {
      return;
    }
    const card = document.getElementById(`source-card-${panel.publicId}`);
    const focusInsideCard = card?.contains(document.activeElement) ?? false;
    if (
      !shouldClosePanelOnEscape({
        panel,
        pending,
        key: event.key,
        isComposing: event.isComposing,
        defaultPrevented: event.defaultPrevented,
        focusInsideCard,
      })
    ) {
      return;
    }
    event.preventDefault();
    void closePanel(panel.kind, panel.publicId);
  }

  function submitting(key: string, panelContext?: DataSourceProblemTarget): SubmitFunction {
    return ({ cancel }) => {
      if (pending !== null) {
        cancel();
        return;
      }
      pending = key;
      return async ({ result, update }) => {
        let outcome: "success" | "other" = "other";
        try {
          await update({ reset: result.type === "success" });
          if (result.type === "success") {
            panel = { kind: "none" };
            outcome = "success";
          }
        } finally {
          if (pending === key) {
            pending = null;
          }
        }
        if (panelContext === undefined || typeof document === "undefined") {
          return;
        }
        await tick();
        if (outcome === "success") {
          if (panel.kind !== "none") {
            return;
          }
          if (panelContext.kind === "edit") {
            const trigger = document.getElementById(panelTriggerId("edit", panelContext.publicId));
            if (trigger) {
              trigger.focus();
            } else {
              focusFallback();
            }
          } else {
            focusFallback();
          }
        } else if (isOpen(panelContext.kind, panelContext.publicId)) {
          const card = document.getElementById(`source-card-${panelContext.publicId}`);
          if (!card?.contains(document.activeElement)) {
            document
              .getElementById(panelFocusTargetId(panelContext.kind, panelContext.publicId))
              ?.focus();
          }
        }
      };
    };
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-6">
  <PageHeader title="Data sources">
    Connect a Grafana, and Sentinel can run project probes against its Loki, Prometheus and Tempo
    datasources.
    {#snippet status()}
      <StatusBadge
        tone={atLimit ? "warning" : "neutral"}
        label={`${data.sources.length} / ${DATA_SOURCES_MAX} connected`}
        live={false}
        size="sm"
      />
    {/snippet}
  </PageHeader>

  {#if problem && !problemShownInline}
    <AlertBanner tone="error">{problem}</AlertBanner>
  {:else if message}
    <AlertBanner tone="ok">{message}</AlertBanner>
  {/if}

  {#if data.sources.length === 0}
    <SurfaceCard as="section" class="space-y-2 text-center">
      <p class="text-sm font-medium text-fg-primary">No data source connected yet</p>
      <p class="mx-auto max-w-md text-xs text-fg-secondary">
        Connect a Grafana below. After that, map a project to its services and add its first probe
        on the project's Observability page.
      </p>
    </SurfaceCard>
  {/if}

  {#each data.sources as source (source.publicId)}
    {@const outcome = CHECK_OUTCOMES[source.lastCheckOutcome]}
    {@const cardId = `source-card-${source.publicId}`}
    {@const headingId = `data-source-${source.publicId}`}
    {@const editId = panelContainerId("edit", source.publicId)}
    {@const editTriggerId = panelTriggerId("edit", source.publicId)}
    {@const editNameId = panelFocusTargetId("edit", source.publicId)}
    {@const disconnectId = panelContainerId("disconnect", source.publicId)}
    {@const disconnectTriggerId = panelTriggerId("disconnect", source.publicId)}
    {@const disconnectConfirmId = panelFocusTargetId("disconnect", source.publicId)}
    <SurfaceCard as="section" id={cardId} class="space-y-4" ariaLabelledby={headingId}>
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="min-w-0 space-y-1">
          <SectionHeading id={headingId} title={source.name} />
          <p class="font-mono text-xs break-all text-fg-secondary">{source.baseUrl}</p>
          <p class="text-xs text-fg-secondary">
            Last check: <Timestamp iso={source.lastCheckedAt} />
          </p>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          {#if !source.enabled}
            <StatusBadge tone="neutral" label="Paused" live={false} size="sm" />
          {/if}
          <StatusBadge tone={outcome.tone} label={outcome.label} live={false} size="sm" />
        </div>
      </div>

      {#if outcome.advice}
        <AlertBanner tone="warning">{outcome.advice}</AlertBanner>
      {/if}
      {#if source.tokenAccess === "elevated"}
        <AlertBanner tone="warning" title="This token can do more than read">
          garimpo only reads. Replace it with the token of a service account that has the Viewer
          role.
        </AlertBanner>
      {:else if source.tokenAccess === "unknown"}
        <AlertBanner tone="status">
          This Grafana doesn't say what the token can do. Make sure its service account has the
          Viewer role.
        </AlertBanner>
      {/if}

      <div class="space-y-2">
        <h3 class="text-xs font-medium uppercase tracking-wider text-fg-secondary">
          Feeds found ({source.feeds.length})
        </h3>
        <ul class="flex flex-wrap gap-2">
          {#each source.feeds as feed (feed.publicId)}
            <li
              class="rounded-control border border-border-default bg-canvas px-3 py-1.5 text-xs
                     text-fg-primary"
            >
              {feed.name}
              <span class="text-fg-secondary">
                · {FEED_TYPE_LABELS[feed.type]}{feed.missingSince ? " · gone from Grafana" : ""}
              </span>
            </li>
          {/each}
        </ul>
      </div>

      <div>
        <div class="flex flex-wrap items-center gap-2">
          <form method="POST" action="?/check" use:enhance={submitting(`check-${source.publicId}`)}>
            <HiddenInput name="publicId" value={source.publicId} />
            <Button
              type="submit"
              variant="secondary"
              size="sm"
              aria-label={`Check again for ${source.name}`}
              disabled={pending !== null}
            >
              {pending === `check-${source.publicId}` ? "Checking..." : "Check again"}
            </Button>
          </form>
          <form
            method="POST"
            action="?/update"
            use:enhance={submitting(`pause-${source.publicId}`)}
          >
            <HiddenInput name="publicId" value={source.publicId} />
            <HiddenInput name="name" value={source.name} />
            <HiddenInput name="enabled" value={String(!source.enabled)} />
            <HiddenInput name="intent" value="pause" />
            <Button
              type="submit"
              variant="secondary"
              size="sm"
              aria-label={source.enabled ? `Pause ${source.name}` : `Resume ${source.name}`}
              disabled={pending !== null}
            >
              {pending === `pause-${source.publicId}`
                ? source.enabled
                  ? "Pausing..."
                  : "Resuming..."
                : source.enabled
                  ? "Pause"
                  : "Resume"}
            </Button>
          </form>
          <Button
            id={editTriggerId}
            variant="secondary"
            size="sm"
            aria-expanded={isOpen("edit", source.publicId)}
            aria-controls={editId}
            aria-label={isOpen("edit", source.publicId)
              ? `Cancel editing ${source.name}`
              : `Replace token or rename ${source.name}`}
            disabled={pending !== null}
            onclick={() => toggle("edit", source.publicId)}
          >
            {isOpen("edit", source.publicId) ? "Cancel" : "Replace token or rename"}
          </Button>
          <Button
            id={disconnectTriggerId}
            variant={isOpen("disconnect", source.publicId) ? "secondary" : "danger"}
            size="sm"
            aria-expanded={isOpen("disconnect", source.publicId)}
            aria-controls={disconnectId}
            aria-label={isOpen("disconnect", source.publicId)
              ? `Keep ${source.name}`
              : `Disconnect ${source.name}`}
            disabled={pending !== null}
            onclick={() => toggle("disconnect", source.publicId)}
          >
            {isOpen("disconnect", source.publicId) ? "Keep" : "Disconnect"}
          </Button>
        </div>

        <div id={editId} hidden={!isOpen("edit", source.publicId)} class="mt-4">
          {#if isOpen("edit", source.publicId)}
            <form
              method="POST"
              action="?/update"
              class="space-y-4"
              use:enhance={submitting(`edit-${source.publicId}`, {
                kind: "edit",
                publicId: source.publicId,
              })}
            >
              {#if problemShownInline}
                <AlertBanner tone="error">{problem}</AlertBanner>
              {/if}
              <HiddenInput name="publicId" value={source.publicId} />
              <HiddenInput name="enabled" value={String(source.enabled)} />
              <HiddenInput name="intent" value="edit" />
              <div class="grid gap-4 sm:grid-cols-2">
                <FormField for={editNameId} label="Name">
                  <TextInput id={editNameId} name="name" mono required value={source.name} />
                </FormField>
                <FormField for={`token-${source.publicId}`} label="New token (empty keeps it)">
                  <TextInput
                    id={`token-${source.publicId}`}
                    name="token"
                    type="password"
                    mono
                    autocomplete="off"
                  />
                </FormField>
              </div>
              <Button
                type="submit"
                size="sm"
                aria-label={`Save ${source.name}`}
                disabled={pending !== null}
              >
                {pending === `edit-${source.publicId}` ? "Saving..." : "Save"}
              </Button>
            </form>
          {/if}
        </div>

        <div id={disconnectId} hidden={!isOpen("disconnect", source.publicId)} class="mt-4">
          {#if isOpen("disconnect", source.publicId)}
            <div class="space-y-3">
              {#if problemShownInline}
                <AlertBanner tone="error">{problem}</AlertBanner>
              {/if}
              <form
                method="POST"
                action="?/disconnect"
                class="flex flex-wrap items-center justify-between gap-3"
                use:enhance={submitting(`disconnect-${source.publicId}`, {
                  kind: "disconnect",
                  publicId: source.publicId,
                })}
              >
                <HiddenInput name="publicId" value={source.publicId} />
                <p class="text-sm text-fg-secondary">
                  garimpo deletes the token and the feeds. It refuses while probes still use them.
                </p>
                <Button
                  id={disconnectConfirmId}
                  type="submit"
                  variant="destructive"
                  size="sm"
                  disabled={pending !== null}
                >
                  {pending === `disconnect-${source.publicId}`
                    ? `Disconnecting ${source.name}...`
                    : `Disconnect ${source.name}`}
                </Button>
              </form>
            </div>
          {/if}
        </div>
      </div>
    </SurfaceCard>
  {/each}

  <SurfaceCard as="section" class="space-y-4" ariaLabelledby="connect-heading">
    <div class="space-y-1">
      <SectionHeading id="connect-heading" title="Connect a Grafana" />
      <p class="text-xs text-fg-secondary">
        In Grafana, add a service account with the Viewer role and make a token for it. garimpo
        encrypts the token and never shows it again.
      </p>
    </div>

    {#if connectProblem}
      <AlertBanner tone="error" title="Nothing was saved">{connectProblem}</AlertBanner>
    {/if}

    {#if atLimit}
      <AlertBanner tone="warning">
        {DATA_SOURCES_MAX} data sources are connected, which is the limit. Disconnect one first.
      </AlertBanner>
    {:else}
      <form method="POST" action="?/connect" class="space-y-4" use:enhance={submitting("connect")}>
        <div class="grid gap-4 sm:grid-cols-2">
          <FormField for="connect-name" label="Name">
            <TextInput
              id="connect-name"
              name="name"
              mono
              required
              placeholder="homelab"
              value={values.name}
            />
          </FormField>
          <FormField for="connect-url" label="URL">
            <TextInput
              id="connect-url"
              name="baseUrl"
              type="url"
              mono
              required
              placeholder="https://grafana.example.com"
              value={values.baseUrl}
            />
          </FormField>
          <FormField for="connect-token" label="Service account token">
            <TextInput
              id="connect-token"
              name="token"
              type="password"
              mono
              required
              autocomplete="off"
              placeholder="glsa_..."
            />
          </FormField>
          <FormField for="connect-transport" label="Transport">
            <SelectInput id="connect-transport" name="transport" value={values.transport}>
              <option value="https">https only</option>
              <option value="private-http">Allow plain http to a private or in-cluster host</option>
            </SelectInput>
          </FormField>
        </div>
        <Button type="submit" size="sm" disabled={pending !== null}>
          {pending === "connect" ? "Connecting..." : "Connect"}
        </Button>
      </form>
    {/if}
  </SurfaceCard>
</div>
