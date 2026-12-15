<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    AlertBanner,
    DataTable,
    StatusBadge,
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

<section class="space-y-8">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Admin &amp; Crons</h1>
      <p class="mt-1 text-sm text-zinc-400">
        Manage account security settings, inspect permissions, and control background crons.
      </p>
    </div>

    <nav class="flex flex-wrap items-center gap-2 text-xs" aria-label="Admin sections">
      <a
        href="/admin"
        aria-current="page"
        class="rounded border border-amber-400/50 bg-amber-400/10 px-3 py-1.5 font-medium
               text-amber-300"
      >
        Overview
      </a>
      <a
        href="/admin/password"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        Password
      </a>
      <a
        href="/admin/totp"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        TOTP 2FA
      </a>
      <a
        href="/admin/passkeys"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        Passkeys
      </a>
      <a
        href="/admin/permissions"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
      >
        Permissions
      </a>
    </nav>
  </div>

  <div class="grid gap-4 md:grid-cols-3">
    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Account</h2>
      <p class="mt-2 break-all font-mono text-xs text-zinc-200">{data.publicId}</p>
      <div class="mt-3">
        <a
          href="/admin/password"
          class="inline-flex min-h-9 items-center text-xs font-medium text-amber-400
                 transition-colors hover:text-amber-300"
        >
          Change password &rarr;
        </a>
      </div>
    </div>

    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">
        Two-Factor Auth (TOTP)
      </h2>
      <p class="mt-2 text-sm text-zinc-300">
        Enroll an authenticator app, generate recovery codes, or remove TOTP.
      </p>
      <div class="mt-3">
        <a
          href="/admin/totp"
          class="inline-flex min-h-9 items-center text-xs font-medium text-amber-400
                 transition-colors hover:text-amber-300"
        >
          Manage TOTP &rarr;
        </a>
      </div>
    </div>

    <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5">
      <h2 class="font-mono text-xs uppercase tracking-wider text-zinc-400">Passkeys</h2>
      {#if data.passkeys.status === "ok"}
        <p class="mt-2 text-sm text-zinc-200">
          {data.passkeys.items.length}
          {data.passkeys.items.length === 1 ? "passkey" : "passkeys"} registered
        </p>
      {:else}
        <p class="mt-2 text-xs text-rose-300">{data.passkeys.message}</p>
      {/if}
      <div class="mt-3">
        <a
          href="/admin/passkeys"
          class="inline-flex min-h-9 items-center text-xs font-medium text-amber-400
                 transition-colors hover:text-amber-300"
        >
          Manage passkeys &rarr;
        </a>
      </div>
    </div>
  </div>

  <div class="space-y-4">
    <div class="flex items-center justify-between gap-4">
      <div>
        <h2 class="text-lg font-semibold tracking-tight">Background Crons</h2>
        <p class="text-xs text-zinc-400">
          Crons default to disabled until explicitly switched on by a permitted admin.
        </p>
      </div>
    </div>

    {#if form?.cronError}
      <div
        role="alert"
        class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"
      >
        {#if form.cronPermissionDenied}
          <p class="font-semibold text-rose-100">Permission denied</p>
          <p class="mt-1">
            {form.cronError}
            {#if form.requiredPermission}
              — missing grant for
              <code class="rounded bg-rose-900/60 px-1.5 py-0.5 font-mono text-xs">
                {form.requiredPermission}
              </code>.
            {/if}
          </p>
        {:else}
          <p>{form.cronError}</p>
        {/if}
      </div>
    {/if}

    {#if form?.cronSuccess}
      <div
        role="status"
        class="rounded-lg border border-emerald-500/40 bg-emerald-950/40 px-4 py-3 text-sm
               text-emerald-200"
      >
        Cron
        <code class="rounded bg-emerald-900/50 px-1.5 py-0.5 font-mono text-xs">
          {form.cronKey}
        </code>
        is now {form.cronEnabled ? "enabled" : "disabled"}.
      </div>
    {/if}

    {#if data.crons.status === "forbidden"}
      <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5 text-sm text-zinc-300">
        <p class="font-medium text-amber-300">Permission required to view crons</p>
        <p class="mt-1 text-xs text-zinc-400">
          {data.crons.message}
          {#if data.crons.requiredPermission}
            (<code class="font-mono text-zinc-300">{data.crons.requiredPermission}</code>)
          {/if}
        </p>
      </div>
    {:else if data.crons.status === "error"}
      <AlertBanner tone="error">{data.crons.message}</AlertBanner>
    {:else if data.crons.items.length === 0}
      <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5 text-sm text-zinc-400">
        No background crons are registered.
      </div>
    {:else}
      <DataTable caption="Background Crons" columns={cronColumns}>
        {#each data.crons.items as cron (cron.key)}
          {@const isEnabled = cron.state.kind === "changed" && cron.state.enabled}
          {@const badge = cronStatusBadge(cron.state)}
          {@const isToggling = togglingKey === cron.key}
          <tr class="hover:bg-zinc-900/50">
            <td class="px-4 py-3.5 font-mono text-xs text-zinc-100">{cron.key}</td>
            <td class="px-4 py-3.5 font-mono text-xs text-fg-secondary">
              every {formatDuration(cron.intervalSeconds)}
              <span class="text-fg-muted">/</span>
              timeout {formatDuration(cron.timeoutSeconds)}
            </td>
            <td class="px-4 py-3.5">
              <StatusBadge tone={badge.tone} label={badge.label} live={false} size="sm" />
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
                <button
                  type="submit"
                  disabled={isToggling}
                  aria-label={isToggling
                    ? `Saving... cron ${cron.key}`
                    : isEnabled
                      ? `Turn Off cron ${cron.key}`
                      : `Turn On cron ${cron.key}`}
                  class={isEnabled
                    ? "rounded border border-rose-500/40 bg-rose-500/10 px-3 py-1 text-xs " +
                      "font-medium text-rose-300 transition-colors hover:bg-rose-500/20 " +
                      "disabled:opacity-50"
                    : "rounded border border-emerald-500/40 bg-emerald-500/10 px-3 py-1 " +
                      "text-xs font-medium text-emerald-300 transition-colors " +
                      "hover:bg-emerald-500/20 disabled:opacity-50"}
                >
                  {#if isToggling}
                    Saving...
                  {:else}
                    {isEnabled ? "Turn Off" : "Turn On"}
                  {/if}
                </button>
              </form>
            </td>
          </tr>
        {/each}
      </DataTable>
    {/if}
  </div>

  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h2 class="text-lg font-semibold tracking-tight">Granted Permissions</h2>
        <p class="text-xs text-zinc-400">RPC grants currently recorded for your admin identity.</p>
      </div>
      <a
        href="/admin/permissions"
        class="text-xs font-medium text-amber-400 transition-colors hover:text-amber-300"
      >
        Manage permissions &rarr;
      </a>
    </div>

    {#if data.permissions.status === "forbidden"}
      <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5 text-sm text-zinc-300">
        <p class="font-medium text-amber-300">Permission required to list grants</p>
        <p class="mt-1 text-xs text-zinc-400">
          {data.permissions.message}
          {#if data.permissions.requiredPermission}
            (<code class="font-mono text-zinc-300">{data.permissions.requiredPermission}</code>)
          {/if}
        </p>
      </div>
    {:else if data.permissions.status === "error"}
      <AlertBanner tone="error">{data.permissions.message}</AlertBanner>
    {:else if data.permissions.items.length === 0}
      <div class="rounded-lg border border-zinc-800 bg-zinc-900/50 p-5 text-sm text-zinc-400">
        No explicit RPC permissions granted.
      </div>
    {:else}
      {#if data.permissions.truncated}
        <div
          role="status"
          class="rounded-lg border border-amber-500/40 bg-amber-950/40 px-4 py-2.5 text-xs
                 text-amber-200"
        >
          Showing the first {data.permissions.items.length} grants; more records exist.
        </div>
      {/if}
      <DataTable caption="Granted Permissions" columns={permissionColumns}>
        {#each data.permissions.items as perm, idx (`${idx}:${perm.method}`)}
          <tr class="hover:bg-zinc-900/50">
            <td class="px-4 py-3 font-mono text-xs text-zinc-100">{perm.method}</td>
            <td class="px-4 py-3">
              {#if perm.status.kind === "active"}
                <span
                  class="rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5
                         py-0.5 font-mono text-xs text-emerald-300"
                >
                  Active
                </span>
              {:else if perm.status.kind === "revoked"}
                <span
                  class="rounded-full border border-rose-500/30 bg-rose-500/10 px-2.5 py-0.5
                         font-mono text-xs text-rose-300"
                >
                  Revoked
                </span>
              {:else}
                <span
                  class="rounded-full border border-zinc-700 bg-zinc-800 px-2.5 py-0.5
                         font-mono text-xs text-zinc-400"
                >
                  Expired
                </span>
              {/if}
            </td>
            <td class="px-4 py-3 text-xs text-zinc-400">{formatTimestamp(perm.grantedAt)}</td>
            <td class="px-4 py-3 text-xs text-zinc-400">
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
  </div>
</section>
