<script lang="ts">
  import { invalidateAll } from "$app/navigation";
  import StepUpModal, {
    StepUpActionError,
    type StepUpMethod,
    type StepUpPayload,
    type StepUpSummaryItem,
  } from "$lib/components/StepUpModal.svelte";
  import {
    AlertBanner,
    Button,
    DataTable,
    SegmentedToggle,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
    type DataTableColumns,
    type SegmentedToggleOption,
  } from "$lib/components/ui";
  import { formatTimestamp, shortId } from "$lib/format";
  import { permissionLabel } from "$lib/labels";
  import {
    LIST_PERMISSIONS_METHOD,
    PERMISSIONED_ADMIN_METHODS,
    isPermissionedAdminMethod,
    isValidAdminPublicId,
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

  const permissionColumns: DataTableColumns = [
    { label: "Permission" },
    { label: "State" },
    { label: "Granted" },
    { label: "Origin / Expiry" },
    { label: "Action", align: "right" },
  ];

  const EXPIRY_OPTIONS: readonly SegmentedToggleOption<ExpiryPreset>[] = [
    { value: "never", label: "Never", title: "Never" },
    { value: "24h", label: "24h", title: "24 hours" },
    { value: "7d", label: "7d", title: "7 days" },
    { value: "30d", label: "30d", title: "30 days" },
    { value: "custom", label: "Custom", title: "Custom date" },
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
  let mounted = $state(false);
  let webauthnSupported = $state(false);
  let nowTick = $state(Date.now());
  let pendingAction = $state<PendingAction | null>(null);
  let statusMessage = $state<string | null>(null);

  const totpEnabled = $derived(data.admin?.status === "authenticated" && data.admin.totpEnabled);
  const canUsePasskey = $derived(webauthnSupported && data.hasPasskeys === true);
  const passwordStepUpLabel = $derived(totpEnabled ? "Password + 2FA" : "Password");
  const stepUpOptions = $derived<readonly SegmentedToggleOption<StepUpMethod>[]>([
    { value: "passkey", label: "Passkey", disabled: !canUsePasskey },
    { value: "password", label: passwordStepUpLabel },
  ]);

  $effect(() => {
    lookupInput = data.targetPublicId;
  });

  $effect(() => {
    if (!canUsePasskey && preferredStepUp === "passkey") {
      preferredStepUp = "password";
    }
  });

  onMount(() => {
    webauthnSupported = isWebAuthnSupported();
    mounted = true;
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
  const canOpenGrantModal = $derived(targetValid && !targetNotFound && expiryPreview.valid);

  const modalSummary = $derived.by((): StepUpSummaryItem[] => {
    if (!pendingAction) {
      return [];
    }
    if (pendingAction.kind === "grant") {
      return [
        { label: "Target Admin", value: pendingAction.publicId, mono: true },
        { label: "Permission", value: permissionLabel(pendingAction.method) },
        { label: "Expiry", value: pendingAction.expiryLabel },
      ];
    }
    return [
      { label: "Target Admin", value: pendingAction.publicId, mono: true },
      { label: "Permission", value: permissionLabel(pendingAction.method) },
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
    if (!targetValid || targetNotFound) {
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
    const label = permissionLabel(action.method);
    if (action.kind === "grant") {
      const expiry = buildExpiryPayload(action.expiry);
      await postPermissionAction("/admin/permissions/grant", {
        publicId: action.publicId,
        method: action.method,
        expiry,
        stepUp,
      });
      statusMessage = `Granted ${label} to ${shortId(action.publicId)}.`;
    } else {
      await postPermissionAction("/admin/permissions/revoke", {
        publicId: action.publicId,
        method: action.method,
        stepUp,
      });
      statusMessage = `Revoked ${label} from ${shortId(action.publicId)}.`;
    }
    try {
      await invalidateAll();
    } catch {
      statusMessage = `${statusMessage} Reload the page to see updated records.`;
    }
  }
</script>

{#snippet grantsHeader()}
  <div
    class="flex flex-wrap items-center justify-between gap-2 border-b border-border-subtle px-5
           py-3.5"
  >
    <div class="flex items-center gap-2.5">
      <h2 class="text-base font-semibold tracking-tight text-fg-primary">Granted Permissions</h2>
      {#if data.permissions.status === "ok"}
        <span
          class="rounded-full border border-border-subtle bg-surface-subtle px-2 py-0.5 font-mono
                 text-[11px] uppercase tracking-wider text-fg-secondary"
        >
          {data.permissions.items.length}
          {data.permissions.items.length === 1 ? "record" : "records"}
        </span>
      {/if}
    </div>
    <span
      class="font-mono text-[11px] uppercase tracking-wider text-fg-muted"
      title={data.targetPublicId}
    >
      Target: {shortId(data.targetPublicId)}
    </span>
  </div>
  {#if data.permissions.status === "ok" && data.permissions.truncated}
    <div class="border-b border-border-subtle px-5 py-3">
      <AlertBanner tone="warning" class="py-2 text-xs">
        Showing the first {data.permissions.items.length} grants; more records exist.
      </AlertBanner>
    </div>
  {/if}
{/snippet}

<section class="space-y-6">
  <SurfaceCard as="div" padding="none" class="px-4 py-3">
    <form
      method="GET"
      action="/admin/permissions"
      class="flex flex-wrap items-center justify-between gap-3"
    >
      <div class="flex min-w-0 flex-1 flex-wrap items-center gap-3">
        <label
          for="target-admin-id"
          class="whitespace-nowrap font-mono text-xs uppercase tracking-wider text-fg-secondary"
        >
          Target Admin Public ID
        </label>
        <TextInput
          id="target-admin-id"
          name="admin"
          type="text"
          size="sm"
          mono
          bind:value={lookupInput}
          placeholder={data.selfPublicId}
          class="sm:w-96"
        />
        <Button type="submit" variant="primary" size="sm">Inspect</Button>
        <a
          href="/admin/permissions"
          class="ml-1 text-xs text-fg-secondary underline underline-offset-4 transition-colors
                 hover:text-fg-primary"
        >
          Reset to self
        </a>
      </div>

      {#if !targetValid}
        <StatusBadge tone="error" label="Invalid public ID" size="sm" live={false} />
      {:else if data.isSelf}
        <StatusBadge tone="neutral" label="Viewing your own grants" size="sm" live={false} />
      {:else}
        <StatusBadge tone="warning" label="Viewing another admin" size="sm" live={false} />
      {/if}
    </form>
  </SurfaceCard>

  {#if statusMessage}
    <AlertBanner tone="ok">{statusMessage}</AlertBanner>
  {/if}

  <div class="grid grid-cols-1 items-start gap-6 lg:grid-cols-12">
    {#if data.permissions.status === "ok" && data.permissions.items.length > 0}
      <DataTable
        caption="Granted Permissions"
        columns={permissionColumns}
        header={grantsHeader}
        class="lg:col-span-8"
      >
        {#each data.permissions.items as perm, idx (`${idx}:${perm.method}`)}
          {@const grantedFormatted = formatTimestamp(perm.grantedAt)}
          {@const [grantedDate, grantedTime] = grantedFormatted.includes(" ")
            ? [
                grantedFormatted.slice(0, grantedFormatted.indexOf(" ")),
                grantedFormatted.slice(grantedFormatted.indexOf(" ") + 1),
              ]
            : [grantedFormatted, ""]}
          <tr class="transition-colors hover:bg-surface-subtle">
            <td class="px-4 py-3">
              <div
                class={perm.status.kind === "active"
                  ? "text-xs font-medium text-fg-primary"
                  : "text-xs text-fg-secondary"}
              >
                {permissionLabel(perm.method)}
              </div>
              <div class="font-mono text-[11px] text-fg-muted">
                {shortRpcName(perm.method)}
              </div>
            </td>
            <td class="whitespace-nowrap px-4 py-3">
              {#if perm.status.kind === "active"}
                <StatusBadge tone="ok" label="Active" size="sm" live={false} />
              {:else if perm.status.kind === "revoked"}
                <StatusBadge tone="error" label="Revoked" size="sm" live={false} />
              {:else}
                <StatusBadge tone="neutral" label="Expired" size="sm" live={false} />
              {/if}
            </td>
            <td class="whitespace-nowrap px-4 py-3 font-mono text-xs text-fg-secondary">
              <div>{grantedDate}</div>
              {#if grantedTime}
                <div class="text-[11px] text-fg-muted">{grantedTime}</div>
              {/if}
            </td>
            <td class="px-4 py-3 text-xs text-fg-secondary">
              {#if perm.status.kind === "revoked"}
                <div title={perm.status.by}>
                  Revoked by
                  <span class="font-mono text-fg-primary">{shortId(perm.status.by)}</span>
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
                  By <span class="font-mono text-fg-primary">{shortId(perm.granter.by)}</span>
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
            <td class="whitespace-nowrap px-4 py-3 text-right">
              {#if perm.status.kind === "active" && isPermissionedAdminMethod(perm.method)}
                {@const method = perm.method}
                {@const revokeLabel =
                  `Revoke ${permissionLabel(method)} for ` + shortId(data.targetPublicId)}
                <Button
                  variant="danger"
                  size="sm"
                  aria-label={revokeLabel}
                  onclick={() => openRevokeModal(method)}
                >
                  Revoke
                </Button>
              {:else}
                <span class="font-mono text-xs text-fg-muted">&mdash;</span>
              {/if}
            </td>
          </tr>
        {/each}
      </DataTable>
    {:else}
      <SurfaceCard as="section" padding="none" class="overflow-hidden lg:col-span-8">
        {@render grantsHeader()}
        <div class="p-5">
          {#if data.permissions.status === "forbidden"}
            <AlertBanner tone="warning" title="Permission required to list grants">
              {data.permissions.message}
              Requires
              <span class="font-medium text-fg-primary">
                {permissionLabel(data.permissions.requiredPermission)}
              </span>
              (<code class="font-mono text-xs text-fg-primary"
                >{data.permissions.requiredPermission}</code
              >).
            </AlertBanner>
          {:else if data.permissions.status === "not_found"}
            <AlertBanner tone="warning" title="Admin not found">
              {data.permissions.message}
            </AlertBanner>
          {:else if data.permissions.status === "error"}
            <AlertBanner tone="error">{data.permissions.message}</AlertBanner>
          {:else}
            <p class="text-sm text-fg-secondary">
              No permissions recorded for
              <code class="font-mono text-xs text-fg-primary">{data.targetPublicId}</code>.
            </p>
          {/if}
        </div>
      </SurfaceCard>
    {/if}

    <SurfaceCard as="aside" padding="sm" class="flex flex-col gap-4 lg:col-span-4">
      <div class="flex items-baseline justify-between gap-2 border-b border-border-subtle pb-3">
        <h2 class="text-base font-semibold tracking-tight text-fg-primary">Grant Permission</h2>
        <p
          class="font-mono text-[11px] uppercase tracking-wider text-fg-muted"
          title={data.targetPublicId}
        >
          Target: {shortId(data.targetPublicId)}
        </p>
      </div>

      {#if !targetValid}
        <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">
          Enter a valid admin public ID (UUIDv7) above before granting permissions.
        </AlertBanner>
      {:else if targetNotFound}
        <AlertBanner tone="warning" class="px-3.5 py-2.5 text-xs">
          No admin account matches this public ID. Inspect an active admin above to add a grant.
        </AlertBanner>
      {/if}

      <SelectInput id="rpc-method" label="Permission" size="sm" bind:value={selectedMethod}>
        {#each PERMISSIONED_ADMIN_METHODS as method (method)}
          <option value={method}>{permissionLabel(method)}</option>
        {/each}
      </SelectInput>

      <div class="flex flex-col gap-1.5">
        <SegmentedToggle
          id="grant-expiry"
          label="Expiry"
          options={EXPIRY_OPTIONS}
          bind:value={expiryPreset}
          tone="accent"
          onchange={() => {
            nowTick = Date.now();
          }}
        />

        {#if expiryPreset === "custom"}
          <div class="mt-1">
            <label for="custom-expiry" class="sr-only">Custom expiry date and time</label>
            <TextInput
              id="custom-expiry"
              type="datetime-local"
              size="sm"
              mono
              bind:value={customExpiryLocal}
              oninput={() => {
                nowTick = Date.now();
              }}
            />
          </div>
        {/if}

        <p
          class={expiryPreview.valid
            ? "font-mono text-[11px] text-fg-muted"
            : "text-xs text-status-error-text"}
        >
          {expiryPreview.helper}
        </p>
      </div>

      <div class="border-t border-border-subtle pt-3">
        <div class="flex flex-col gap-2">
          <SegmentedToggle
            id="grant-step-up"
            label="Step-Up Verification"
            options={stepUpOptions}
            bind:value={preferredStepUp}
            tone="neutral"
          />
          {#if !canUsePasskey}
            {#if mounted && !webauthnSupported}
              <p class="text-xs text-status-warning-text">
                WebAuthn passkeys are not supported in this browser. Verify with
                {passwordStepUpLabel}.
              </p>
            {:else if data.hasPasskeys === false}
              <p class="text-xs text-status-warning-text">
                No passkeys registered. Add one under
                <a
                  href="/admin/passkeys"
                  class="underline underline-offset-2 hover:text-fg-primary"
                >
                  Passkeys
                </a>
                or verify with {passwordStepUpLabel}.
              </p>
            {:else if data.hasPasskeys === null}
              <p class="text-xs text-status-warning-text">
                Passkey status unavailable. Verify with {passwordStepUpLabel}.
              </p>
            {/if}
          {/if}
          <p class="text-xs text-fg-secondary">
            {#if preferredStepUp === "passkey"}
              Confirm with your registered security key or passkey.
            {:else if totpEnabled}
              Enter your current password and TOTP or recovery code.
            {:else}
              Enter your current password to verify.
            {/if}
          </p>
        </div>
      </div>

      <Button
        type="button"
        variant="primary"
        fullWidth
        disabled={!canOpenGrantModal}
        onclick={openGrantModal}
        class="mt-1"
      >
        {preferredStepUp === "passkey"
          ? "Verify with Passkey & Grant"
          : totpEnabled
            ? "Verify with Password + 2FA & Grant"
            : "Verify with Password & Grant"}
      </Button>
    </SurfaceCard>
  </div>
</section>

<StepUpModal
  open={pendingAction !== null}
  title={pendingAction?.kind === "revoke"
    ? "Confirm Permission Revocation"
    : "Confirm Permission Grant"}
  description={pendingAction?.kind === "revoke"
    ? "Verify your identity to revoke this active permission immediately."
    : "Verify your identity to grant this permission."}
  summaryItems={modalSummary}
  confirmLabel={pendingAction?.kind === "revoke" ? "Revoke permission" : "Grant permission"}
  confirmTone={pendingAction?.kind === "revoke" ? "danger" : "primary"}
  hasPasskeys={data.hasPasskeys}
  {totpEnabled}
  initialMethod={preferredStepUp}
  onConfirm={handleConfirmStepUp}
  onClose={() => {
    pendingAction = null;
  }}
/>
