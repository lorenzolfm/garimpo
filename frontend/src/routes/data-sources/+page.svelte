<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import {
    AlertBanner,
    Button,
    FormField,
    HiddenInput,
    PageHeader,
    SectionHeading,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import {
    CHECK_OUTCOMES,
    DATA_SOURCES_MAX,
    FEED_TYPE_LABELS,
    type ConnectFormValues,
  } from "$lib/data-sources";
  import type { PageProps, SubmitFunction } from "./$types";

  let { data, form }: PageProps = $props();

  type Panel = { kind: "none" } | { kind: "edit" | "disconnect"; publicId: string };

  let panel = $state<Panel>({ kind: "none" });
  let pending = $state<string | null>(null);

  const connectProblem = $derived(form && "connectProblem" in form ? form.connectProblem : null);
  const problem = $derived(form && "problem" in form ? form.problem : null);
  const message = $derived(form && "message" in form ? form.message : null);
  const values = $derived<ConnectFormValues>(
    form && "values" in form && form.values
      ? form.values
      : { name: "", baseUrl: "", transport: "https" },
  );
  const atLimit = $derived(data.sources.length >= DATA_SOURCES_MAX);

  function toggle(kind: "edit" | "disconnect", publicId: string) {
    panel = isOpen(kind, publicId) ? { kind: "none" } : { kind, publicId };
  }

  function isOpen(kind: "edit" | "disconnect", publicId: string): boolean {
    return panel.kind === kind && panel.publicId === publicId;
  }

  function submitting(key: string): SubmitFunction {
    return () => {
      pending = key;
      return async ({ result, update }) => {
        try {
          await update({ reset: result.type === "success" });
          if (result.type === "success") {
            panel = { kind: "none" };
          }
        } finally {
          pending = null;
        }
      };
    };
  }
</script>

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

  {#if problem}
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
    {@const headingId = `data-source-${source.publicId}`}
    {@const editId = `edit-${source.publicId}`}
    {@const disconnectId = `disconnect-${source.publicId}`}
    <SurfaceCard as="section" class="space-y-4" ariaLabelledby={headingId}>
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

      <div class="flex flex-wrap items-center gap-2">
        <form method="POST" action="?/check" use:enhance={submitting(`check-${source.publicId}`)}>
          <HiddenInput name="publicId" value={source.publicId} />
          <Button type="submit" variant="secondary" size="sm" disabled={pending !== null}>
            {pending === `check-${source.publicId}` ? "Checking..." : "Check again"}
          </Button>
        </form>
        <form method="POST" action="?/update" use:enhance={submitting(`pause-${source.publicId}`)}>
          <HiddenInput name="publicId" value={source.publicId} />
          <HiddenInput name="name" value={source.name} />
          <HiddenInput name="enabled" value={String(!source.enabled)} />
          <Button type="submit" variant="secondary" size="sm" disabled={pending !== null}>
            {source.enabled ? "Pause" : "Resume"}
          </Button>
        </form>
        <Button
          variant="secondary"
          size="sm"
          aria-expanded={isOpen("edit", source.publicId)}
          aria-controls={editId}
          disabled={pending !== null}
          onclick={() => toggle("edit", source.publicId)}
        >
          {isOpen("edit", source.publicId) ? "Cancel" : "Replace token or rename"}
        </Button>
        <Button
          variant={isOpen("disconnect", source.publicId) ? "secondary" : "danger"}
          size="sm"
          aria-expanded={isOpen("disconnect", source.publicId)}
          aria-controls={disconnectId}
          disabled={pending !== null}
          onclick={() => toggle("disconnect", source.publicId)}
        >
          {isOpen("disconnect", source.publicId) ? "Keep" : "Disconnect"}
        </Button>
      </div>

      <div id={editId}>
        {#if isOpen("edit", source.publicId)}
          <form
            method="POST"
            action="?/update"
            class="space-y-4"
            use:enhance={submitting(`edit-${source.publicId}`)}
          >
            <HiddenInput name="publicId" value={source.publicId} />
            <HiddenInput name="enabled" value={String(source.enabled)} />
            <div class="grid gap-4 sm:grid-cols-2">
              <FormField for={`name-${source.publicId}`} label="Name">
                <TextInput
                  id={`name-${source.publicId}`}
                  name="name"
                  mono
                  required
                  value={source.name}
                />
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
            <Button type="submit" size="sm" disabled={pending !== null}>
              {pending === `edit-${source.publicId}` ? "Saving..." : "Save"}
            </Button>
          </form>
        {/if}
      </div>

      <div id={disconnectId}>
        {#if isOpen("disconnect", source.publicId)}
          <form
            method="POST"
            action="?/disconnect"
            class="flex flex-wrap items-center justify-between gap-3"
            use:enhance={submitting(`disconnect-${source.publicId}`)}
          >
            <HiddenInput name="publicId" value={source.publicId} />
            <p class="text-sm text-fg-secondary">
              garimpo deletes the token and the feeds. It refuses while probes still use them.
            </p>
            <Button type="submit" variant="destructive" size="sm" disabled={pending !== null}>
              Disconnect {source.name}
            </Button>
          </form>
        {/if}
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
