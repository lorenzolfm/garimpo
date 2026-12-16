<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import StepUpModal, {
    StepUpActionError,
    type StepUpMethod,
    type StepUpPayload,
    type StepUpSummaryItem,
  } from "$lib/components/StepUpModal.svelte";
  import { formatTimestamp, shortId } from "$lib/format";
  import {
    LIST_PERMISSIONS_METHOD,
    PERMISSIONED_ADMIN_METHODS,
    isPermissionedAdminMethod,
    isValidAdminPublicId,
    rpcServicePath,
    shortRpcName,
    validatePermissionExpiry,
    type PermissionExpiryPayload,
    type PermissionedAdminMethod,
  } from "$lib/permissions";
  import { isWebAuthnSupported } from "$lib/webauthn";
  import { onMount } from "svelte";
  import type { PageData } from "./$types";

  type ExpiryPreset = "never" | "24h" | "7d" | "30d" | "custom";
  type RelativeExpiryPreset = Exclude<ExpiryPreset, "never" | "custom">;

  type PendingGrantExpiry =
    | { kind: "never" }
    | { kind: "preset"; preset: RelativeExpiryPreset }
    | { kind: "custom"; expiresAtIso: string };

  type PendingAction =
    | {
        kind: "grant";
        publicId: string;
        method: PermissionedAdminMethod;
        expiry: PendingGrantExpiry;
        expiryLabel: string;
      }
    | {
        kind: "revoke";
        publicId: string;
        method: PermissionedAdminMethod;
      };

  const EXPIRY_PRESETS: Array<{ id: ExpiryPreset; label: string; title: string }> = [
    { id: "never", label: "Never", title: "Never" },
    { id: "24h", label: "24h", title: "24 hours" },
    { id: "7d", label: "7d", title: "7 days" },
    { id: "30d", label: "30d", title: "30 days" },
    { id: "custom", label: "Custom", title: "Custom date" },
  ];

  const PRESET_MS: Record<Exclude<ExpiryPreset, "never" | "custom">, number> = {
    "24h": 24 * 60 * 60 * 1_000,
    "7d": 7 * 24 * 60 * 60 * 1_000,
    "30d": 30 * 24 * 60 * 60 * 1_000,
  };

  let { data }: { data: PageData } = $props();

  let lookupInput = $state("");
  let selectedMethod = $state<PermissionedAdminMethod>(LIST_PERMISSIONS_METHOD);
  let expiryPreset = $state<ExpiryPreset>("7d");
  let customExpiryLocal = $state("");
  let preferredStepUp = $state<StepUpMethod>("password");
  let webauthnSupported = $state(false);
  let nowTick = $state(Date.now());
  let pendingAction = $state<PendingAction | null>(null);
  let statusMessage = $state<string | null>(null);

  $effect(() => {
    lookupInput = data.targetPublicId;
  });

  onMount(() => {
    webauthnSupported = isWebAuthnSupported();
    if (webauthnSupported && data.hasPasskeys === true) {
      preferredStepUp = "passkey";
    }
    nowTick = Date.now();
  });

  function computeCustomIso(localValue: string): string | null {
    if (!localValue.trim()) {
      return null;
    }
    const parsed = new Date(localValue);
    if (Number.isNaN(parsed.getTime())) {
      return null;
    }
    return parsed.toISOString();
  }

  const expiryPreview = $derived.by(() => {
    if (expiryPreset === "never") {
      return {
        valid: true as const,
        helper: "No automatic expiration (manual revoke required)",
        summary: "Never (no expiry)",
        iso: null as string | null,
      };
    }
    if (expiryPreset === "custom") {
      const iso = computeCustomIso(customExpiryLocal);
      if (!iso) {
        return {
          valid: false as const,
          helper: "Select a custom date and time (max 365 days ahead).",
          summary: "",
          iso: null as string | null,
        };
      }
      const checked = validatePermissionExpiry({ kind: "expires_at", expiresAt: iso }, nowTick);
      if (!checked.ok) {
        return {
          valid: false as const,
          helper: checked.error,
          summary: "",
          iso: null as string | null,
        };
      }
      const formatted = formatTimestamp(iso);
      return {
        valid: true as const,
        helper: `Expires ${formatted} (max 365 days)`,
        summary: formatted,
        iso,
      };
    }
    const iso = new Date(nowTick + PRESET_MS[expiryPreset]).toISOString();
    const formatted = formatTimestamp(iso);
    return {
      valid: true as const,
      helper: `Expires ${formatted} (max 365 days)`,
      summary: `${expiryPreset} (${formatted})`,
      iso,
    };
  });

  const targetValid = $derived(data.targetValid ?? isValidAdminPublicId(data.targetPublicId));
  const targetNotFound = $derived(data.permissions.status === "not_found");
  const canOpenGrantModal = $derived(
    targetValid && !data.isSelf && !targetNotFound && expiryPreview.valid,
  );

  const modalSummary = $derived.by((): StepUpSummaryItem[] => {
    if (!pendingAction) {
      return [];
    }
    if (pendingAction.kind === "grant") {
      return [
        { label: "Target Admin", value: pendingAction.publicId, mono: true },
        { label: "RPC Method", value: pendingAction.method, mono: true },
        { label: "Expiry", value: pendingAction.expiryLabel },
      ];
    }
    return [
      { label: "Target Admin", value: pendingAction.publicId, mono: true },
      { label: "RPC Method", value: pendingAction.method, mono: true },
    ];
  });

  function resolvePendingGrantExpiry(
    nowMs: number,
  ): { expiry: PendingGrantExpiry; label: string } | null {
    if (expiryPreset === "never") {
      return { expiry: { kind: "never" }, label: "Never (no expiry)" };
    }
    if (expiryPreset === "custom") {
      const iso = computeCustomIso(customExpiryLocal);
      if (!iso) {
        return null;
      }
      const checked = validatePermissionExpiry({ kind: "expires_at", expiresAt: iso }, nowMs);
      if (!checked.ok) {
        return null;
      }
      return { expiry: { kind: "custom", expiresAtIso: iso }, label: formatTimestamp(iso) };
    }
    const iso = new Date(nowMs + PRESET_MS[expiryPreset]).toISOString();
    return {
      expiry: { kind: "preset", preset: expiryPreset },
      label: `${expiryPreset} (${formatTimestamp(iso)})`,
    };
  }

  function openGrantModal() {
    if (!targetValid || data.isSelf || targetNotFound) {
      return;
    }
    const now = Date.now();
    nowTick = now;
    const resolved = resolvePendingGrantExpiry(now);
    if (!resolved) {
      return;
    }
    statusMessage = null;
    pendingAction = {
      kind: "grant",
      publicId: data.targetPublicId,
      method: selectedMethod,
      expiry: resolved.expiry,
      expiryLabel: resolved.label,
    };
  }

  function openRevokeModal(method: PermissionedAdminMethod) {
    if (!targetValid) {
      return;
    }
    statusMessage = null;
    pendingAction = {
      kind: "revoke",
      publicId: data.targetPublicId,
      method,
    };
  }

  function buildExpiryPayload(expiry: PendingGrantExpiry): PermissionExpiryPayload {
    if (expiry.kind === "never") {
      return { kind: "never" };
    }
    if (expiry.kind === "custom") {
      return { kind: "expires_at", expiresAt: expiry.expiresAtIso };
    }
    const expiresAt = new Date(Date.now() + PRESET_MS[expiry.preset]).toISOString();
    return { kind: "expires_at", expiresAt };
  }

  async function postPermissionAction(url: string, payload: Record<string, unknown>) {
    const response = await fetch(url, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        accept: "application/json",
      },
      body: JSON.stringify(payload),
    });

    let body: { ok?: boolean; error?: string; requiredPermission?: string } | null = null;
    const contentType = response.headers.get("content-type") ?? "";
    if (contentType.includes("application/json")) {
      try {
        body = (await response.json()) as {
          ok?: boolean;
          error?: string;
          requiredPermission?: string;
        };
      } catch {
        body = null;
      }
    }

    if (!response.ok) {
      if (response.status === 401) {
        throw new StepUpActionError(
          body?.error || "Your session has expired. Please sign in again.",
        );
      }
      throw new StepUpActionError(
        body?.error || "Permission request failed. Please try again.",
        body?.requiredPermission,
      );
    }

    if (!body || body.ok !== true) {
      throw new StepUpActionError("Unexpected server response. Reload to verify permission state.");
    }
  }

  async function handleConfirmStepUp(stepUp: StepUpPayload) {
    const action = pendingAction;
    if (!action) {
      throw new StepUpActionError("No pending permission action to confirm.");
    }
    if (action.kind === "grant") {
      const expiry = buildExpiryPayload(action.expiry);
      await postPermissionAction("/admin/permissions/grant", {
        publicId: action.publicId,
        method: action.method,
        expiry,
        stepUp,
      });
      statusMessage = `Granted ${shortRpcName(action.method)} to ${shortId(action.publicId)}.`;
    } else {
      await postPermissionAction("/admin/permissions/revoke", {
        publicId: action.publicId,
        method: action.method,
        stepUp,
      });
      statusMessage = `Revoked ${shortRpcName(action.method)} from ${shortId(action.publicId)}.`;
    }
    try {
      await invalidateAll();
    } catch {
      statusMessage = `${statusMessage} Reload the page to see updated records.`;
    }
  }
</script>

<section class="space-y-6">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <h1 class="text-2xl font-semibold tracking-tight">Admin Permissions</h1>
      <p class="mt-1 text-sm text-zinc-400">
        Inspect any admin's RBAC grants, add time-bounded permissions, or revoke active access.
      </p>
    </div>

    <nav class="flex flex-wrap items-center gap-2 text-xs" aria-label="Admin sections">
      <a
        href="/admin"
        class="rounded border border-zinc-800 bg-zinc-900 px-3 py-1.5 font-medium text-zinc-300
               transition-colors hover:border-zinc-700 hover:text-zinc-100"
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
        aria-current="page"
        class="rounded border border-amber-400/50 bg-amber-400/10 px-3 py-1.5 font-medium
               text-amber-300"
      >
        Permissions
      </a>
    </nav>
  </div>

  <form
    method="GET"
    action="/admin/permissions"
    class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-zinc-800
           bg-zinc-900/50 px-4 py-3"
  >
    <div class="flex min-w-0 flex-1 flex-wrap items-center gap-3">
      <label
        for="target-admin-id"
        class="whitespace-nowrap font-mono text-xs uppercase tracking-wider text-zinc-400"
      >
        Target Admin Public ID
      </label>
      <input
        id="target-admin-id"
        name="admin"
        type="text"
        bind:value={lookupInput}
        placeholder={data.selfPublicId}
        class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-1.5 font-mono text-xs
               text-zinc-100 placeholder:text-fg-muted focus:border-amber-400/60 focus:outline-none
               sm:w-96"
      />
      <button
        type="submit"
        class="rounded-lg bg-amber-500 px-4 py-1.5 text-xs font-semibold text-zinc-950
               transition-colors hover:bg-amber-400"
      >
        Inspect
      </button>
      <a
        href="/admin/permissions"
        class="ml-1 text-xs text-zinc-400 underline underline-offset-4 transition-colors
               hover:text-zinc-200"
      >
        Reset to self
      </a>
    </div>

    {#if !targetValid}
      <span
        class="whitespace-nowrap rounded-lg border border-rose-500/40 bg-rose-950/50 px-2.5 py-1
               font-mono text-[11px] text-rose-200"
      >
        Invalid public ID
      </span>
    {:else if data.isSelf}
      <span
        class="whitespace-nowrap rounded-lg border border-zinc-700 bg-zinc-800/70 px-2.5 py-1
               font-mono text-[11px] text-zinc-300"
      >
        Viewing your own grants
      </span>
    {:else}
      <span
        class="whitespace-nowrap rounded-lg border border-amber-400/30 bg-amber-400/10 px-2.5 py-1
               font-mono text-[11px] text-amber-300"
      >
        Viewing another admin
      </span>
    {/if}
  </form>

  {#if statusMessage}
    <div
      role="status"
      class="rounded-lg border border-emerald-500/40 bg-emerald-950/40 px-4 py-3 text-sm
             text-emerald-200"
    >
      {statusMessage}
    </div>
  {/if}

  <div class="grid grid-cols-1 items-start gap-6 lg:grid-cols-12">
    <section class="overflow-hidden rounded-xl border border-zinc-800 bg-zinc-900/40 lg:col-span-8">
      <div class="flex items-center justify-between border-b border-zinc-800 px-5 py-3.5">
        <h2 class="text-base font-semibold tracking-tight text-zinc-100">Granted Permissions</h2>
        {#if data.permissions.status === "ok"}
          <span class="font-mono text-[11px] uppercase tracking-wider text-zinc-400">
            {data.permissions.items.length}
            {data.permissions.items.length === 1 ? "record" : "records"}
          </span>
        {/if}
      </div>

      {#if data.permissions.status === "forbidden"}
        <div class="p-5 text-sm text-zinc-300">
          <p class="font-medium text-amber-300">Permission required to list grants</p>
          <p class="mt-1 text-xs text-zinc-400">
            {data.permissions.message}
            (<code class="font-mono text-zinc-300">{data.permissions.requiredPermission}</code>)
          </p>
        </div>
      {:else if data.permissions.status === "not_found"}
        <div class="p-5 text-sm text-zinc-300">
          <p class="font-medium text-amber-300">Admin not found</p>
          <p class="mt-1 text-xs text-zinc-400">{data.permissions.message}</p>
        </div>
      {:else if data.permissions.status === "error"}
        <div class="p-5 text-sm text-rose-300">
          {data.permissions.message}
        </div>
      {:else if data.permissions.items.length === 0}
        <div class="p-5 text-sm text-zinc-400">
          No RPC permissions recorded for
          <code class="font-mono text-xs text-zinc-300">{data.targetPublicId}</code>.
        </div>
      {:else}
        {#if data.permissions.truncated}
          <div
            role="status"
            class="border-b border-amber-500/30 bg-amber-950/40 px-5 py-2.5 text-xs text-amber-200"
          >
            Showing the first {data.permissions.items.length} grants; more records exist.
          </div>
        {/if}

        <div class="overflow-x-auto">
          <table class="w-full border-collapse text-left text-sm">
            <thead
              class="border-b border-zinc-800 bg-zinc-900/80 font-mono text-[11px] uppercase
                     tracking-wider text-zinc-400"
            >
              <tr>
                <th class="px-3.5 py-3">RPC Method</th>
                <th class="px-2.5 py-3">State</th>
                <th class="px-2.5 py-3">Granted</th>
                <th class="px-2.5 py-3">Origin / Expiry</th>
                <th class="px-3.5 py-3 text-right">Action</th>
              </tr>
            </thead>
            <tbody class="divide-y divide-zinc-800/80">
              {#each data.permissions.items as perm, idx (`${idx}:${perm.method}`)}
                {@const grantedFormatted = formatTimestamp(perm.grantedAt)}
                {@const [grantedDate, grantedTime] = grantedFormatted.includes(" ")
                  ? [
                      grantedFormatted.slice(0, grantedFormatted.indexOf(" ")),
                      grantedFormatted.slice(grantedFormatted.indexOf(" ") + 1),
                    ]
                  : [grantedFormatted, ""]}
                <tr class="transition-colors hover:bg-zinc-900/60">
                  <td class="px-3.5 py-3">
                    <div
                      class={perm.status.kind === "active"
                        ? "font-mono text-xs font-medium text-zinc-100"
                        : "font-mono text-xs text-zinc-400"}
                    >
                      {shortRpcName(perm.method)}
                    </div>
                    <div class="font-mono text-[11px] text-fg-muted">
                      {rpcServicePath(perm.method)}
                    </div>
                  </td>
                  <td class="whitespace-nowrap px-2.5 py-3">
                    {#if perm.status.kind === "active"}
                      <span
                        class="inline-flex items-center rounded-md border border-emerald-500/30
                               bg-emerald-500/10 px-2 py-0.5 font-mono text-[11px] text-emerald-300"
                      >
                        Active
                      </span>
                    {:else if perm.status.kind === "revoked"}
                      <span
                        class="inline-flex items-center rounded-md border border-rose-500/30
                               bg-rose-500/10 px-2 py-0.5 font-mono text-[11px] text-rose-300"
                      >
                        Revoked
                      </span>
                    {:else}
                      <span
                        class="inline-flex items-center rounded-md border border-zinc-700
                               bg-zinc-800 px-2 py-0.5 font-mono text-[11px] text-zinc-400"
                      >
                        Expired
                      </span>
                    {/if}
                  </td>
                  <td class="whitespace-nowrap px-2.5 py-3 font-mono text-xs text-zinc-400">
                    <div>{grantedDate}</div>
                    {#if grantedTime}
                      <div class="text-[11px] text-fg-muted">{grantedTime}</div>
                    {/if}
                  </td>
                  <td class="px-2.5 py-3 text-xs text-zinc-400">
                    {#if perm.status.kind === "revoked"}
                      <div title={perm.status.by}>
                        Revoked by
                        <span class="font-mono text-zinc-300">{shortId(perm.status.by)}</span>
                      </div>
                      {#if perm.status.at}
                        <div class="font-mono text-[11px] text-fg-muted">
                          {formatTimestamp(perm.status.at)}
                        </div>
                      {/if}
                    {:else if perm.granter.kind === "at_creation"}
                      <div>Granted at creation</div>
                      <div class="text-[11px] text-fg-muted">no expiry</div>
                    {:else}
                      <div title={perm.granter.by}>
                        By <span class="font-mono text-zinc-300">{shortId(perm.granter.by)}</span>
                      </div>
                      <div class="font-mono text-[11px] text-fg-muted">
                        {#if perm.granter.expiresAt}
                          {perm.status.kind === "expired" ? "expired" : "expires"}
                          {formatTimestamp(perm.granter.expiresAt)}
                        {:else}
                          no expiry
                        {/if}
                      </div>
                    {/if}
                  </td>
                  <td class="whitespace-nowrap px-3.5 py-3 text-right">
                    {#if perm.status.kind === "active" && isPermissionedAdminMethod(perm.method)}
                      {@const method = perm.method}
                      <button
                        type="button"
                        onclick={() => openRevokeModal(method)}
                        class="rounded-md border border-rose-500/40 bg-rose-500/10 px-2.5 py-1
                               text-xs font-medium text-rose-300 transition-colors
                               hover:bg-rose-500/20"
                      >
                        Revoke
                      </button>
                    {:else}
                      <span class="font-mono text-xs text-fg-muted">&mdash;</span>
                    {/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>

    <aside
      class="flex flex-col gap-4 rounded-xl border border-zinc-800 bg-zinc-900/40 p-5 lg:col-span-4"
    >
      <div class="border-b border-zinc-800 pb-3">
        <h2 class="text-base font-semibold tracking-tight text-zinc-100">Grant Permission</h2>
        <p class="mt-0.5 text-xs text-zinc-400" title={data.targetPublicId}>
          Target:
          <span class="font-mono text-zinc-200">{shortId(data.targetPublicId)}</span>
        </p>
      </div>

      {#if !targetValid}
        <div
          role="note"
          class="rounded-lg border border-rose-500/40 bg-rose-950/30 px-3.5 py-2.5 text-xs
                 text-rose-200"
        >
          Enter a valid admin public ID (UUIDv7) above before granting permissions.
        </div>
      {:else if targetNotFound}
        <div
          role="note"
          class="rounded-lg border border-amber-500/40 bg-amber-950/30 px-3.5 py-2.5 text-xs
                 text-amber-200"
        >
          No admin account matches this public ID. Inspect an active admin above to add a grant.
        </div>
      {:else if data.isSelf}
        <div
          role="note"
          class="rounded-lg border border-amber-500/40 bg-amber-950/30 px-3.5 py-2.5 text-xs
                 text-amber-200"
        >
          Admins cannot grant permissions to themselves. Inspect another active admin's public ID
          above to add a grant.
        </div>
      {/if}

      <div class="flex flex-col gap-1.5">
        <label
          for="rpc-method"
          class="font-mono text-[11px] uppercase tracking-wider text-zinc-400"
        >
          RPC Method
        </label>
        <select
          id="rpc-method"
          bind:value={selectedMethod}
          class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono text-xs
                 text-zinc-100 focus:border-amber-400/60 focus:outline-none"
        >
          {#each PERMISSIONED_ADMIN_METHODS as method (method)}
            <option value={method}>{shortRpcName(method)} &mdash; AdminService</option>
          {/each}
        </select>
      </div>

      <div class="flex flex-col gap-1.5">
        <span class="font-mono text-[11px] uppercase tracking-wider text-zinc-400">Expiry</span>
        <div class="grid grid-cols-5 gap-1 rounded-lg border border-zinc-800 bg-zinc-950 p-1">
          {#each EXPIRY_PRESETS as preset (preset.id)}
            <button
              type="button"
              title={preset.title}
              aria-pressed={expiryPreset === preset.id}
              onclick={() => {
                expiryPreset = preset.id;
                nowTick = Date.now();
              }}
              class={expiryPreset === preset.id
                ? "rounded bg-amber-500 py-1.5 text-xs font-semibold text-zinc-950 " +
                  "transition-colors"
                : "rounded py-1.5 text-xs text-zinc-400 transition-colors hover:text-zinc-100"}
            >
              {preset.label}
            </button>
          {/each}
        </div>

        {#if expiryPreset === "custom"}
          <div class="mt-1">
            <label for="custom-expiry" class="sr-only">Custom expiry date and time</label>
            <input
              id="custom-expiry"
              type="datetime-local"
              bind:value={customExpiryLocal}
              oninput={() => {
                nowTick = Date.now();
              }}
              class="w-full rounded-lg border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono
                     text-xs text-zinc-100 focus:border-amber-400/60 focus:outline-none"
            />
          </div>
        {/if}

        <p
          class={expiryPreview.valid
            ? "font-mono text-[11px] text-fg-muted"
            : "text-xs text-rose-300"}
        >
          {expiryPreview.helper}
        </p>
      </div>

      <div class="border-t border-zinc-800 pt-3">
        <div class="flex flex-col gap-2">
          <span class="font-mono text-[11px] uppercase tracking-wider text-zinc-400">
            Step-Up Verification
          </span>
          <div class="grid grid-cols-2 gap-1 rounded-lg border border-zinc-800 bg-zinc-950 p-1">
            <button
              type="button"
              aria-pressed={preferredStepUp === "passkey"}
              onclick={() => {
                preferredStepUp = "passkey";
              }}
              class={preferredStepUp === "passkey"
                ? "rounded border border-zinc-700 bg-zinc-800 py-1.5 text-xs font-medium " +
                  "text-zinc-100 transition-colors"
                : "rounded py-1.5 text-xs text-zinc-400 transition-colors hover:text-zinc-100"}
            >
              Passkey
            </button>
            <button
              type="button"
              aria-pressed={preferredStepUp === "password"}
              onclick={() => {
                preferredStepUp = "password";
              }}
              class={preferredStepUp === "password"
                ? "rounded border border-zinc-700 bg-zinc-800 py-1.5 text-xs font-medium " +
                  "text-zinc-100 transition-colors"
                : "rounded py-1.5 text-xs text-zinc-400 transition-colors hover:text-zinc-100"}
            >
              Password + 2FA
            </button>
          </div>
          <p class="text-xs text-zinc-400">
            {#if preferredStepUp === "passkey"}
              Confirm with your registered security key or passkey.
            {:else}
              Enter your current password and optional TOTP or recovery code.
            {/if}
          </p>
        </div>
      </div>

      <button
        type="button"
        disabled={!canOpenGrantModal}
        onclick={openGrantModal}
        class="mt-1 w-full rounded-lg bg-amber-500 px-4 py-2.5 text-sm font-semibold text-zinc-950
               transition-colors hover:bg-amber-400 disabled:cursor-not-allowed
               disabled:opacity-40"
      >
        {preferredStepUp === "passkey"
          ? "Verify with Passkey & Grant"
          : "Verify with Password + 2FA & Grant"}
      </button>
    </aside>
  </div>
</section>

<StepUpModal
  open={pendingAction !== null}
  title={pendingAction?.kind === "revoke"
    ? "Confirm Permission Revocation"
    : "Confirm Permission Grant"}
  description={pendingAction?.kind === "revoke"
    ? "Verify your identity to revoke this active permission immediately."
    : "Verify your identity to grant this RPC permission."}
  summaryItems={modalSummary}
  confirmLabel={pendingAction?.kind === "revoke" ? "Revoke permission" : "Grant permission"}
  confirmTone={pendingAction?.kind === "revoke" ? "danger" : "primary"}
  hasPasskeys={data.hasPasskeys}
  initialMethod={preferredStepUp}
  onConfirm={handleConfirmStepUp}
  onClose={() => {
    pendingAction = null;
  }}
/>
