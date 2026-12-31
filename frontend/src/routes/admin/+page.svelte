<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import StatusBadge, { type StatusTone } from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import { createGuardedEnhance } from "$lib/form-submit";
  import { formatDuration, shortId } from "$lib/format";
  import { assertInvariant, assertNever } from "$lib/invariant";
  import { permissionLabel } from "$lib/labels";
  import type { ActionData, PageData } from "./$types";

  type CronState = Extract<PageData["crons"], { status: "ok" }>["items"][number]["state"];

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let togglingKey = $state<string | null>(null);

  function toggleCronEnhance(cronKey: string) {
    assertInvariant(cronKey.trim().length > 0, "cronKey must be non-empty");
    return createGuardedEnhance({
      isPending: () => togglingKey !== null,
      onStart: () => {
        togglingKey = cronKey;
      },
      onFinish: () => {
        assertInvariant(togglingKey === cronKey, "toggleCronEnhance must own togglingKey");
        togglingKey = null;
      },
    });
  }

  const cronColumns: DataTableColumns = [
    { label: "Cron Key" },
    { label: "Schedule" },
    { label: "Status" },
    { label: "Last Changed" },
    { label: "Action", align: "right" },
  ];

  const permissionColumns: DataTableColumns = [
    { label: "Permission" },
    { label: "State" },
    { label: "Granted" },
    { label: "Origin / Expiry" },
  ];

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
  <section aria-label="Security Overview" class="grid grid-cols-1 gap-5 md:grid-cols-3">
    <SurfaceCard padding="sm" class="flex flex-col justify-between gap-4">
      <div class="space-y-2.5">
        <div class="flex items-center justify-between gap-2">
          <SectionHeading title="Account" level="h2" />
          <svg
            aria-hidden="true"
            class="h-4 w-4 shrink-0 text-fg-muted"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <rect width="18" height="14" x="3" y="5" rx="2" />
            <circle cx="9" cy="12" r="2" />
            <path d="M15 10h2" />
            <path d="M15 14h2" />
          </svg>
        </div>
        <p class="font-mono text-xs text-fg-secondary">
          ID:
          <code
            class="break-all rounded-control border border-border-subtle bg-surface-header px-1.5
                   py-0.5 text-fg-primary"
          >
            {data.publicId}
          </code>
        </p>
      </div>
      <div>
        <a
          href="/admin/password"
          class="inline-flex min-h-11 items-center rounded-sm font-mono text-xs font-medium
                 text-fg-primary underline underline-offset-4 hover:decoration-2 sm:min-h-9"
        >
          Change password &rarr;
        </a>
      </div>
    </SurfaceCard>

    <SurfaceCard padding="sm" class="flex flex-col justify-between gap-4">
      <div class="space-y-2.5">
        <div class="flex items-center justify-between gap-2">
          <SectionHeading title="Two-Factor Auth (TOTP)" level="h2" />
          <svg
            aria-hidden="true"
            class={["h-4 w-4 shrink-0", data.totpEnabled ? "text-status-ok-dot" : "text-fg-muted"]}
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
            {#if data.totpEnabled}
              <path d="m9 12 2 2 4-4" />
            {/if}
          </svg>
        </div>
        <div>
          <StatusBadge
            tone={data.totpEnabled ? "ok" : "neutral"}
            label={data.totpEnabled ? "Enabled" : "Not enabled"}
            size="sm"
            live={false}
          />
        </div>
        <p class="text-sm leading-relaxed text-fg-secondary">
          {#if data.totpEnabled}
            Authenticator app verification is active for your account.
          {:else}
            Enroll an authenticator app to require a 6-digit code and recovery codes.
          {/if}
        </p>
      </div>
      <div>
        <a
          href="/admin/totp"
          class="inline-flex min-h-11 items-center rounded-sm font-mono text-xs font-medium
                 text-fg-primary underline underline-offset-4 hover:decoration-2 sm:min-h-9"
        >
          {data.totpEnabled ? "Manage TOTP" : "Set up TOTP"} &rarr;
        </a>
      </div>
    </SurfaceCard>

    <SurfaceCard padding="sm" class="flex flex-col justify-between gap-4">
      <div class="space-y-2.5">
        <div class="flex items-center justify-between gap-2">
          <SectionHeading title="Passkeys" level="h2" />
          <svg
            aria-hidden="true"
            class="h-4 w-4 shrink-0 text-fg-muted"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <circle cx="7.5" cy="15.5" r="4.5" />
            <path d="m21 2-9.6 9.6" />
            <path d="m15.5 7.5 3 3L22 7l-3-3" />
          </svg>
        </div>
        {#if data.passkeys.status === "ok"}
          <p class="text-sm leading-relaxed text-fg-secondary">
            {data.passkeys.items.length}
            {data.passkeys.items.length === 1 ? "passkey" : "passkeys"} registered
          </p>
        {:else}
          <p class="text-xs text-status-error-text">{data.passkeys.message}</p>
        {/if}
      </div>
      <div>
        <a
          href="/admin/passkeys"
          class="inline-flex min-h-11 items-center rounded-sm font-mono text-xs font-medium
                 text-fg-primary underline underline-offset-4 hover:decoration-2 sm:min-h-9"
        >
          Manage passkeys &rarr;
        </a>
      </div>
    </SurfaceCard>
  </section>

  <section aria-label="Background Crons" class="space-y-3.5">
    <div class="space-y-1">
      <SectionHeading title="Background Crons">
        {#snippet icon()}
          <svg
            class="h-4 w-4"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.75"
            stroke-linecap="round"
            stroke-linejoin="round"
          >
            <circle cx="12" cy="12" r="10" />
            <polyline points="12 6 12 12 16 14" />
          </svg>
        {/snippet}
      </SectionHeading>
      <p class="text-xs text-fg-secondary">
        Crons default to disabled until explicitly switched on by a permitted admin.
      </p>
    </div>

    {#if form?.cronError}
      <AlertBanner tone="error" title={form.cronPermissionDenied ? "Permission denied" : undefined}>
        {form.cronError}
        {#if form.cronPermissionDenied && form.requiredPermission}
          Missing permission:
          <span class="font-medium text-fg-primary">{permissionLabel(form.requiredPermission)}</span
          >.
        {/if}
      </AlertBanner>
    {/if}

    {#if form?.cronSuccess}
      <AlertBanner tone="ok">
        Cron
        <code
          class="rounded-control border border-status-ok-border bg-canvas px-1.5 py-0.5 font-mono
                 text-xs"
        >
          {form.cronKey}
        </code>
        is now {form.cronEnabled ? "enabled" : "disabled"}.
      </AlertBanner>
    {/if}

    {#if data.crons.status === "forbidden"}
      <AlertBanner tone="warning" title="Permission required to view crons">
        {data.crons.message}
        {#if data.crons.requiredPermission}
          Requires
          <span class="font-medium text-fg-primary"
            >{permissionLabel(data.crons.requiredPermission)}</span
          >.
        {/if}
      </AlertBanner>
    {:else if data.crons.status === "error"}
      <AlertBanner tone="error">{data.crons.message}</AlertBanner>
    {:else if data.crons.items.length === 0}
      <SurfaceCard as="div" padding="sm">
        <p class="text-sm text-fg-secondary">No background crons are registered.</p>
      </SurfaceCard>
    {:else}
      <DataTable caption="Background Crons" columns={cronColumns} stickyLastColumn>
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
              <StatusBadge tone={badge.tone} label={badge.label} live={false} size="sm" />
            </td>
            <td class="px-4 py-3.5 font-mono text-xs text-fg-secondary">
              {#if cron.state.kind === "never_changed"}
                <span class="text-fg-muted">Never changed</span>
              {:else}
                <div><Timestamp iso={cron.state.at} /></div>
                <div class="text-[11px] text-fg-muted" title={cron.state.by}>
                  by {shortId(cron.state.by)}
                </div>
              {/if}
            </td>
            <td class="px-4 py-3.5 text-right">
              <form method="POST" action="?/toggleCron" use:enhance={toggleCronEnhance(cron.key)}>
                <input type="hidden" name="key" value={cron.key} />
                <input type="hidden" name="enabled" value={isEnabled ? "false" : "true"} />
                <Button
                  type="submit"
                  variant="secondary"
                  size="sm"
                  disabled={togglingKey !== null}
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

  <section aria-label="Granted Permissions" class="space-y-3.5">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div class="space-y-1">
        <SectionHeading title="Granted Permissions">
          {#snippet icon()}
            <svg
              class="h-4 w-4"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.75"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
              <rect width="6" height="5" x="9" y="11" rx="1" />
              <path d="M10 11V9a2 2 0 1 1 4 0v2" />
            </svg>
          {/snippet}
        </SectionHeading>
        <p class="text-xs text-fg-secondary">
          Capabilities currently granted to your admin identity.
        </p>
      </div>
      <a
        href="/admin/permissions"
        class="inline-flex min-h-11 items-center rounded-sm font-mono text-xs font-medium
               text-fg-primary underline underline-offset-4 hover:decoration-2 sm:min-h-9"
      >
        Manage permissions &rarr;
      </a>
    </div>

    {#if data.permissions.status === "forbidden"}
      <AlertBanner tone="warning" title="Permission required to list grants">
        {data.permissions.message}
        {#if data.permissions.requiredPermission}
          Requires
          <span class="font-medium text-fg-primary"
            >{permissionLabel(data.permissions.requiredPermission)}</span
          >.
        {/if}
      </AlertBanner>
    {:else if data.permissions.status === "error"}
      <AlertBanner tone="error">{data.permissions.message}</AlertBanner>
    {:else if data.permissions.items.length === 0}
      <SurfaceCard as="div" padding="sm">
        <p class="text-sm text-fg-secondary">No explicit permissions granted.</p>
      </SurfaceCard>
    {:else}
      {#if data.permissions.truncated}
        <AlertBanner tone="warning">
          Showing the first {data.permissions.items.length} grants; more records exist.
        </AlertBanner>
      {/if}
      <DataTable caption="Granted Permissions" columns={permissionColumns}>
        {#each data.permissions.items as perm, idx (`${idx}:${perm.method}`)}
          <tr class="transition-colors hover:bg-surface-subtle">
            <td class="px-4 py-3.5 text-xs font-medium text-fg-primary">
              {permissionLabel(perm.method)}
            </td>
            <td class="px-4 py-3.5">
              {#if perm.status.kind === "active"}
                <StatusBadge tone="ok" label="Active" size="sm" live={false} />
              {:else if perm.status.kind === "revoked"}
                <StatusBadge tone="error" label="Revoked" size="sm" live={false} />
              {:else}
                <StatusBadge tone="neutral" label="Expired" size="sm" live={false} />
              {/if}
            </td>
            <td class="px-4 py-3.5 font-mono text-xs text-fg-secondary">
              <Timestamp iso={perm.grantedAt} />
            </td>
            <td class="px-4 py-3.5 font-mono text-xs text-fg-secondary">
              {#if perm.granter.kind === "at_creation"}
                Granted at creation (no expiry)
              {:else}
                <span title={perm.granter.by}>By {shortId(perm.granter.by)}</span>
                {#if perm.granter.expiresAt}
                  &middot; expires <Timestamp iso={perm.granter.expiresAt} />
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
