<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    AdminSubNav,
    AlertBanner,
    Button,
    DataTable,
    PageHeader,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
    type DataTableColumns,
    type StatusTone,
  } from "$lib/components/ui";
  import { formatDuration, formatTimestamp, shortId } from "$lib/format";
  import type { ActionData, PageData } from "./$types";

  type CronState = Extract<PageData["crons"], { status: "ok" }>["items"][number]["state"];

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let togglingKey = $state<string | null>(null);

  const cronColumns: DataTableColumns = [
    { label: "Cron Key" },
    { label: "Schedule" },
    { label: "Status" },
    { label: "Last Changed" },
    { label: "Action", align: "right" },
  ];

  const permissionColumns: DataTableColumns = [
    { label: "RPC Method" },
    { label: "State" },
    { label: "Granted" },
    { label: "Origin / Expiry" },
  ];

  function assertNever(value: never): never {
    throw new Error(`Unexpected variant: ${String(value)}`);
  }

  function cronStatusBadge(state: CronState): { tone: StatusTone; label: string } {
    if (state.kind === "never_changed") {
      return { tone: "neutral", label: "Disabled (default)" };
    }
    if (state.kind === "changed") {
      return state.enabled
        ? { tone: "ok", label: "Enabled" }
        : { tone: "neutral", label: "Disabled" };
    }
    return assertNever(state);
  }
</script>

<div class="space-y-8">
  <PageHeader title="Admin & Crons">
    Manage account security settings, inspect permissions, and control background crons.
    {#snippet status()}
      <AdminSubNav current="/admin" />
    {/snippet}
  </PageHeader>

  <div class="grid gap-5 md:grid-cols-3">
    <SurfaceCard class="flex flex-col justify-between">
      <div>
        <SectionHeading title="Account" />
        <p class="mt-3 break-all font-mono text-xs text-fg-primary">{data.publicId}</p>
      </div>
      <div class="mt-4">
        <a
          href="/admin/password"
          class="inline-flex min-h-9 items-center text-xs font-medium text-accent transition-colors
                 hover:text-accent-hover"
        >
          Change password &rarr;
        </a>
      </div>
    </SurfaceCard>

    <SurfaceCard class="flex flex-col justify-between">
      <div>
        <SectionHeading title="Two-Factor Auth (TOTP)" />
        <p class="mt-3 text-sm leading-relaxed text-fg-secondary">
          Enroll an authenticator app, generate recovery codes, or remove TOTP.
        </p>
      </div>
      <div class="mt-4">
        <a
          href="/admin/totp"
          class="inline-flex min-h-9 items-center text-xs font-medium text-accent transition-colors
                 hover:text-accent-hover"
        >
          Manage TOTP &rarr;
        </a>
      </div>
    </SurfaceCard>

    <SurfaceCard class="flex flex-col justify-between">
      <div>
        <SectionHeading title="Passkeys" />
        {#if data.passkeys.status === "ok"}
          <p class="mt-3 text-sm text-fg-primary">
            {data.passkeys.items.length}
            {data.passkeys.items.length === 1 ? "passkey" : "passkeys"} registered
          </p>
        {:else}
          <p class="mt-3 text-xs text-status-error-text">{data.passkeys.message}</p>
        {/if}
      </div>
      <div class="mt-4">
        <a
          href="/admin/passkeys"
          class="inline-flex min-h-9 items-center text-xs font-medium text-accent transition-colors
                 hover:text-accent-hover"
        >
          Manage passkeys &rarr;
        </a>
      </div>
    </SurfaceCard>
  </div>

  <section class="space-y-4">
    <div>
      <SectionHeading title="Background Crons" />
      <p class="mt-1 text-xs text-fg-secondary">
        Crons default to disabled until explicitly switched on by a permitted admin.
      </p>
    </div>

    {#if form?.cronError}
      <AlertBanner tone="error" title={form.cronPermissionDenied ? "Permission denied" : undefined}>
        {form.cronError}
        {#if form.cronPermissionDenied && form.requiredPermission}
          — missing grant for
          <code
            class="rounded-control border border-status-error-border bg-canvas/40 px-1.5 py-0.5
                   font-mono text-xs"
          >
            {form.requiredPermission}
          </code>.
        {/if}
      </AlertBanner>
    {/if}

    {#if form?.cronSuccess}
      <AlertBanner tone="ok">
        Cron
        <code
          class="rounded-control border border-status-ok-border bg-canvas/40 px-1.5 py-0.5 font-mono
                 text-xs"
        >
          {form.cronKey}
        </code>
        is now {form.cronEnabled ? "enabled" : "disabled"}.
      </AlertBanner>
    {/if}

    {#if data.crons.status === "forbidden"}
      <SurfaceCard padding="sm">
        <p class="text-sm font-medium text-status-warning-text">
          Permission required to view crons
        </p>
        <p class="mt-1 text-xs text-fg-secondary">
          {data.crons.message}
          {#if data.crons.requiredPermission}
            (<code class="font-mono text-fg-primary">{data.crons.requiredPermission}</code>)
          {/if}
        </p>
      </SurfaceCard>
    {:else if data.crons.status === "error"}
      <AlertBanner tone="error">{data.crons.message}</AlertBanner>
    {:else if data.crons.items.length === 0}
      <SurfaceCard padding="sm">
        <p class="text-sm text-fg-secondary">No background crons are registered.</p>
      </SurfaceCard>
    {:else}
      <DataTable caption="Background Crons" columns={cronColumns}>
        {#each data.crons.items as cron (cron.key)}
          {@const isEnabled = cron.state.kind === "changed" && cron.state.enabled}
          {@const badge = cronStatusBadge(cron.state)}
          {@const isToggling = togglingKey === cron.key}
          <tr class="transition-colors hover:bg-surface-subtle">
            <td class="px-4 py-3.5 font-mono text-xs text-fg-primary">{cron.key}</td>
            <td class="px-4 py-3.5 font-mono text-xs text-fg-secondary">
              every {formatDuration(cron.intervalSeconds)}
              <span class="text-fg-muted">/</span>
              timeout {formatDuration(cron.timeoutSeconds)}
            </td>
            <td class="px-4 py-3.5">
              <StatusBadge tone={badge.tone} label={badge.label} size="sm" live={false} />
            </td>
            <td class="px-4 py-3.5 text-xs text-fg-secondary">
              {#if cron.state.kind === "never_changed"}
                <span class="text-fg-muted">Never changed</span>
              {:else}
                <div>{formatTimestamp(cron.state.at)}</div>
                <div class="font-mono text-[11px] text-fg-muted" title={cron.state.by}>
                  by {shortId(cron.state.by)}
                </div>
              {/if}
            </td>
            <td class="px-4 py-3.5 text-right">
              <form
                method="POST"
                action="?/toggleCron"
                use:enhance={() => {
                  togglingKey = cron.key;
                  return async ({ update }) => {
                    togglingKey = null;
                    await update();
                  };
                }}
              >
                <input type="hidden" name="key" value={cron.key} />
                <input type="hidden" name="enabled" value={isEnabled ? "false" : "true"} />
                <Button
                  type="submit"
                  variant={isEnabled ? "destructive" : "success"}
                  size="sm"
                  disabled={isToggling}
                  aria-label={isToggling
                    ? `Saving... cron ${cron.key}`
                    : isEnabled
                      ? `Turn Off cron ${cron.key}`
                      : `Turn On cron ${cron.key}`}
                >
                  {#if isToggling}
                    Saving...
                  {:else}
                    {isEnabled ? "Turn Off" : "Turn On"}
                  {/if}
                </Button>
              </form>
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>

  <section class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <SectionHeading title="Granted Permissions" />
        <p class="mt-1 text-xs text-fg-secondary">
          RPC grants currently recorded for your admin identity.
        </p>
      </div>
      <a
        href="/admin/permissions"
        class="inline-flex min-h-9 items-center text-xs font-medium text-accent transition-colors
               hover:text-accent-hover"
      >
        Manage permissions &rarr;
      </a>
    </div>

    {#if data.permissions.status === "forbidden"}
      <SurfaceCard padding="sm">
        <p class="text-sm font-medium text-status-warning-text">
          Permission required to list grants
        </p>
        <p class="mt-1 text-xs text-fg-secondary">
          {data.permissions.message}
          {#if data.permissions.requiredPermission}
            (<code class="font-mono text-fg-primary">{data.permissions.requiredPermission}</code>)
          {/if}
        </p>
      </SurfaceCard>
    {:else if data.permissions.status === "error"}
      <AlertBanner tone="error">{data.permissions.message}</AlertBanner>
    {:else if data.permissions.items.length === 0}
      <SurfaceCard padding="sm">
        <p class="text-sm text-fg-secondary">No explicit RPC permissions granted.</p>
      </SurfaceCard>
    {:else}
      {#if data.permissions.truncated}
        <AlertBanner tone="warning" class="py-2.5 text-xs">
          Showing the first {data.permissions.items.length} grants; more records exist.
        </AlertBanner>
      {/if}
      <DataTable caption="Granted Permissions" columns={permissionColumns}>
        {#each data.permissions.items as perm, idx (`${idx}:${perm.method}`)}
          <tr class="transition-colors hover:bg-surface-subtle">
            <td class="px-4 py-3 font-mono text-xs text-fg-primary">{perm.method}</td>
            <td class="px-4 py-3">
              {#if perm.status.kind === "active"}
                <StatusBadge tone="ok" label="Active" size="sm" live={false} />
              {:else if perm.status.kind === "revoked"}
                <StatusBadge tone="error" label="Revoked" size="sm" live={false} />
              {:else}
                <StatusBadge tone="neutral" label="Expired" size="sm" live={false} />
              {/if}
            </td>
            <td class="px-4 py-3 text-xs text-fg-secondary">
              {formatTimestamp(perm.grantedAt)}
            </td>
            <td class="px-4 py-3 text-xs text-fg-secondary">
              {#if perm.granter.kind === "at_creation"}
                Granted at creation (no expiry)
              {:else}
                <span title={perm.granter.by}>By {shortId(perm.granter.by)}</span>
                {#if perm.granter.expiresAt}
                  &middot; expires {formatTimestamp(perm.granter.expiresAt)}
                {:else}
                  &middot; no expiry
                {/if}
              {/if}
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </section>
</div>
