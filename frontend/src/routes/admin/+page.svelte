<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    AdminSubNav,
    AlertBanner,
    Button,
    PageHeader,
    SectionHeading,
    StatusBadge,
    SurfaceCard,
  } from "$lib/components/ui";
  import { formatDuration, formatTimestamp, shortId } from "$lib/format";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let togglingKey = $state<string | null>(null);
</script>

<div class="space-y-8">
  <PageHeader title="Admin & Crons">
    Manage account security settings, inspect permissions, and control background crons.
    {#snippet status()}
      <AdminSubNav />
    {/snippet}
  </PageHeader>

  <div class="grid gap-5 md:grid-cols-3">
    <SurfaceCard class="flex flex-col justify-between">
      <div>
        <SectionHeading title="Account" />
        <p class="mt-3 break-all font-mono text-xs text-fg-primary">{data.publicId}</p>
      </div>
      <div class="mt-5">
        <a
          href="/admin/password"
          class="text-xs font-medium text-accent transition-colors hover:text-accent-hover"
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
      <div class="mt-5">
        <a
          href="/admin/totp"
          class="text-xs font-medium text-accent transition-colors hover:text-accent-hover"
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
      <div class="mt-5">
        <a
          href="/admin/passkeys"
          class="text-xs font-medium text-accent transition-colors hover:text-accent-hover"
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
      <AlertBanner tone="success">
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
      <SurfaceCard as="div" padding="none" class="overflow-hidden">
        <div class="overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead
              class="border-b border-border-subtle bg-surface-elevated/60 font-mono text-xs
                     uppercase tracking-wider text-fg-muted"
            >
              <tr>
                <th class="px-4 py-3">Cron Key</th>
                <th class="px-4 py-3">Schedule</th>
                <th class="px-4 py-3">Status</th>
                <th class="px-4 py-3">Last Changed</th>
                <th class="px-4 py-3 text-right">Action</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border-subtle">
              {#each data.crons.items as cron (cron.key)}
                {@const isEnabled = cron.state.kind === "changed" && cron.state.enabled}
                <tr class="transition-colors hover:bg-surface-subtle">
                  <td class="px-4 py-3.5 font-mono text-xs text-fg-primary">{cron.key}</td>
                  <td class="px-4 py-3.5 font-mono text-xs text-fg-secondary">
                    every {formatDuration(cron.intervalSeconds)}
                    <span class="text-fg-muted">/</span>
                    timeout {formatDuration(cron.timeoutSeconds)}
                  </td>
                  <td class="px-4 py-3.5">
                    {#if isEnabled}
                      <StatusBadge tone="ok" label="Enabled" size="sm" live={false} />
                    {:else}
                      <StatusBadge
                        tone="neutral"
                        label={cron.state.kind === "never_changed"
                          ? "Disabled (default)"
                          : "Disabled"}
                        size="sm"
                        live={false}
                      />
                    {/if}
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
                        disabled={togglingKey === cron.key}
                      >
                        {#if togglingKey === cron.key}
                          Saving...
                        {:else}
                          {isEnabled ? "Turn Off" : "Turn On"}
                        {/if}
                      </Button>
                    </form>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </SurfaceCard>
    {/if}
  </section>

  <section class="space-y-4">
    <div>
      <SectionHeading title="Granted Permissions" />
      <p class="mt-1 text-xs text-fg-secondary">
        RPC grants currently recorded for your admin identity.
      </p>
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
      <SurfaceCard as="div" padding="none" class="overflow-hidden">
        <div class="overflow-x-auto">
          <table class="w-full text-left text-sm">
            <thead
              class="border-b border-border-subtle bg-surface-elevated/60 font-mono text-xs
                     uppercase tracking-wider text-fg-muted"
            >
              <tr>
                <th class="px-4 py-3">RPC Method</th>
                <th class="px-4 py-3">State</th>
                <th class="px-4 py-3">Granted</th>
                <th class="px-4 py-3">Origin / Expiry</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-border-subtle">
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
            </tbody>
          </table>
        </div>
      </SurfaceCard>
    {/if}
  </section>
</div>
