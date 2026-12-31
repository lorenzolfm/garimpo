<script lang="ts">
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { invalidateAll } from "$app/navigation";
  import LazyDialogFallback from "$lib/components/LazyDialogFallback.svelte";
  import StepUpMethodToggle from "$lib/components/StepUpMethodToggle.svelte";
  import { createLazyComponentController, type LazyComponentState } from "$lib/lazy-component";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type DataTableColumns } from "$lib/components/ui/DataTable.svelte";
  import SegmentedToggle, {
    type SegmentedToggleOption,
  } from "$lib/components/ui/SegmentedToggle.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { shortId } from "$lib/format";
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
  import {
    StepUpActionError,
    canTriggerStepUp,
    isMethodEnabled,
    resolveStepUp,
    stepUpMethodLabel,
    type StepUpMethod,
    type StepUpModalComponent,
    type StepUpPayload,
    type StepUpSummaryItem,
    type WebAuthnSupport,
  } from "$lib/step-up";
  import { isWebAuthnSupported } from "$lib/webauthn";
  import { onDestroy, onMount, tick } from "svelte";
  import type { PageData } from "./$types";

  type ExpiryPreset = "never" | "24h" | "7d" | "30d" | "custom";
  type RelativeExpiryPreset = Exclude<ExpiryPreset, "never" | "custom">;

  type PendingGrantExpiry =
    | { kind: "never" }
    | { kind: "preset"; preset: RelativeExpiryPreset; expiresAtIso: string }
    | { kind: "custom"; expiresAtIso: string };

  type PendingAction =
    | {
        kind: "grant";
        publicId: string;
        method: PermissionedAdminMethod;
        expiry: PendingGrantExpiry;
      }
    | {
        kind: "revoke";
        publicId: string;
        method: PermissionedAdminMethod;
        rowIndex: number;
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

  const PRESET_MS: Record<RelativeExpiryPreset, number> = {
    "24h": 24 * 60 * 60 * 1_000,
    "7d": 7 * 24 * 60 * 60 * 1_000,
    "30d": 30 * 24 * 60 * 60 * 1_000,
  };

  let { data }: { data: PageData } = $props();

  let lookupInput = $state("");
  let selectedMethod = $state<PermissionedAdminMethod>(LIST_PERMISSIONS_METHOD);
  let expiryPreset = $state<ExpiryPreset>("7d");
  let customExpiryLocal = $state("");
  let preferredStepUp = $state<StepUpMethod>("passkey");
  let webauthnSupport = $state<WebAuthnSupport>("checking");
  let nowTick = $state(Date.now());
  let pendingAction = $state<PendingAction | null>(null);
  let statusMessage = $state<string | null>(null);
  let stepUpTriggerEl: HTMLElement | null = null;
  let closeFocusGeneration = 0;
  const stepUpModalLoader = createLazyComponentController<StepUpModalComponent>({
    label: "verification dialog",
    load: () => import("$lib/components/StepUpModal.svelte"),
    onStateChange: (next) => {
      stepUpModalState = next;
    },
  });
  let stepUpModalState = $state.raw<LazyComponentState<StepUpModalComponent>>(
    stepUpModalLoader.getState(),
  );

  onDestroy(() => {
    closeFocusGeneration += 1;
    stepUpModalLoader.dispose();
  });

  $effect(() => {
    if (pendingAction !== null) {
      stepUpModalLoader.ensure();
    } else if (stepUpModalState.kind === "failed") {
      stepUpModalLoader.resetFailed();
    }
  });

  function captureStepUpTrigger() {
    closeFocusGeneration += 1;
    if (typeof document !== "undefined" && document.activeElement instanceof HTMLElement) {
      stepUpTriggerEl = document.activeElement;
    } else {
      stepUpTriggerEl = null;
    }
  }

  function resolveNextRevokeFocusTarget(revokedIndex: number): HTMLElement | null {
    if (typeof document === "undefined") {
      return null;
    }
    const activeIndices: number[] = [];
    if (data.permissions.status === "ok") {
      for (let i = 0; i < data.permissions.items.length; i += 1) {
        const perm = data.permissions.items[i];
        if (perm.status.kind === "active" && isPermissionedAdminMethod(perm.method)) {
          activeIndices.push(i);
        }
      }
    }
    const nextIndex =
      activeIndices.find((i) => i >= revokedIndex) ?? activeIndices[activeIndices.length - 1];
    if (nextIndex !== undefined) {
      const button = document.getElementById(`revoke-perm-${nextIndex}`);
      if (button instanceof HTMLButtonElement && !button.disabled) {
        return button;
      }
    }
    return document.getElementById("rpc-method");
  }

  function closePendingAction() {
    const trigger = stepUpTriggerEl;
    const closedAction = pendingAction;
    stepUpTriggerEl = null;
    pendingAction = null;
    stepUpModalLoader.resetFailed();
    const generation = ++closeFocusGeneration;
    if (trigger !== null || closedAction?.kind === "revoke") {
      void tick().then(() => {
        if (
          generation !== closeFocusGeneration ||
          pendingAction !== null ||
          typeof document === "undefined"
        ) {
          return;
        }
        if (trigger !== null && trigger.isConnected) {
          if (document.activeElement !== trigger) {
            trigger.focus();
          }
          return;
        }
        if (closedAction?.kind === "revoke") {
          resolveNextRevokeFocusTarget(closedAction.rowIndex)?.focus();
        }
      });
    }
  }

  const totpEnabled = $derived(data.totpEnabled);
  const stepUpResolution = $derived(
    resolveStepUp(webauthnSupport, data.passkeyEnrollment, totpEnabled, preferredStepUp),
  );
  const stepUpLabel = $derived(
    stepUpResolution.kind === "ready"
      ? stepUpMethodLabel(stepUpResolution.method, totpEnabled)
      : "Passkey",
  );

  $effect(() => {
    lookupInput = data.targetPublicId;
  });

  onMount(() => {
    webauthnSupport = isWebAuthnSupported() ? "supported" : "unsupported";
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

  const expiryPreview = $derived.by((): PendingGrantExpiry | { kind: "invalid"; error: string } => {
    if (expiryPreset === "never") return { kind: "never" };
    if (expiryPreset === "custom") {
      const iso = computeCustomIso(customExpiryLocal);
      if (!iso) {
        return {
          kind: "invalid",
          error: "Select a custom date and time (max 365 days ahead).",
        };
      }
      const checked = validatePermissionExpiry({ kind: "expires_at", expiresAt: iso }, nowTick);
      return checked.ok
        ? { kind: "custom", expiresAtIso: iso }
        : { kind: "invalid", error: checked.error };
    }
    return {
      kind: "preset",
      preset: expiryPreset,
      expiresAtIso: new Date(nowTick + PRESET_MS[expiryPreset]).toISOString(),
    };
  });

  const targetValid = $derived(data.targetValid ?? isValidAdminPublicId(data.targetPublicId));
  const targetNotFound = $derived(data.permissions.status === "not_found");
  const stepUpReady = $derived(canTriggerStepUp(stepUpResolution));
  const canOpenGrantModal = $derived(
    targetValid && !targetNotFound && expiryPreview.kind !== "invalid" && stepUpReady,
  );
  const canOpenRevokeModal = $derived(targetValid && stepUpReady);

  const modalSummary = $derived.by((): StepUpSummaryItem[] => {
    if (!pendingAction) {
      return [];
    }
    if (pendingAction.kind === "grant") {
      return [
        { label: "Target Admin", value: pendingAction.publicId, mono: true },
        { label: "Permission", value: permissionLabel(pendingAction.method) },
        pendingAction.expiry.kind === "never"
          ? { label: "Expiry", value: "Never (no expiry)" }
          : {
              label: "Expiry",
              timestamp: pendingAction.expiry.expiresAtIso,
              value:
                pendingAction.expiry.kind === "preset" ? pendingAction.expiry.preset : undefined,
            },
      ];
    }
    return [
      { label: "Target Admin", value: pendingAction.publicId, mono: true },
      { label: "Permission", value: permissionLabel(pendingAction.method) },
    ];
  });

  function openGrantModal() {
    if (!targetValid || targetNotFound || !stepUpReady) {
      return;
    }
    nowTick = Date.now();
    if (expiryPreview.kind === "invalid") return;
    statusMessage = null;
    captureStepUpTrigger();
    pendingAction = {
      kind: "grant",
      publicId: data.targetPublicId,
      method: selectedMethod,
      expiry: expiryPreview,
    };
  }

  function openRevokeModal(method: PermissionedAdminMethod, rowIndex: number) {
    if (!canOpenRevokeModal) {
      return;
    }
    statusMessage = null;
    captureStepUpTrigger();
    pendingAction = {
      kind: "revoke",
      publicId: data.targetPublicId,
      method,
      rowIndex,
    };
  }

  function buildExpiryPayload(expiry: PendingGrantExpiry): PermissionExpiryPayload {
    if (expiry.kind === "never") {
      return { kind: "never" };
    }
    return { kind: "expires_at", expiresAt: expiry.expiresAtIso };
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
          class="ml-1 inline-flex min-h-11 items-center text-xs text-fg-secondary underline
                 underline-offset-4 transition-colors hover:text-fg-primary sm:min-h-9"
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
        stickyLastColumn
      >
        {#each data.permissions.items as perm, idx (`${idx}:${perm.method}`)}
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
              <Timestamp iso={perm.grantedAt} /></td
            >
            <td class="px-4 py-3 text-xs text-fg-secondary">
              {#if perm.status.kind === "revoked"}
                <div title={perm.status.by}>
                  Revoked by
                  <span class="font-mono text-fg-primary">{shortId(perm.status.by)}</span>
                </div>
                {#if perm.status.at}
                  <div class="font-mono text-[11px] text-fg-muted">
                    <Timestamp iso={perm.status.at} />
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
                    <Timestamp iso={perm.granter.expiresAt} />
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
                  id={`revoke-perm-${idx}`}
                  variant="danger"
                  size="sm"
                  disabled={!canOpenRevokeModal}
                  aria-label={revokeLabel}
                  onclick={() => openRevokeModal(method, idx)}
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
          tone="strong"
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
              aria-invalid={expiryPreview.kind === "invalid" ? "true" : undefined}
              aria-describedby="custom-expiry-feedback"
              bind:value={customExpiryLocal}
              oninput={() => {
                nowTick = Date.now();
              }}
            />
          </div>
        {/if}

        <p
          id="custom-expiry-feedback"
          role={expiryPreview.kind === "invalid" ? "alert" : undefined}
          class={expiryPreview.kind !== "invalid"
            ? "font-mono text-[11px] text-fg-muted"
            : "text-xs text-status-error-text"}
        >
          {#if expiryPreview.kind === "never"}
            No automatic expiration (manual revoke required)
          {:else if expiryPreview.kind === "invalid"}
            {expiryPreview.error}
          {:else}
            Expires <Timestamp iso={expiryPreview.expiresAtIso} /> (max 365 days)
          {/if}
        </p>
      </div>

      <div class="border-t border-border-subtle pt-3">
        <div class="flex flex-col gap-2">
          <StepUpMethodToggle
            id="grant-step-up"
            resolution={stepUpResolution}
            onchange={(nextMethod) => {
              if (isMethodEnabled(stepUpResolution, nextMethod)) {
                preferredStepUp = nextMethod;
              }
            }}
          />
          <p class="text-xs text-fg-secondary">
            {#if stepUpResolution.kind === "checking"}
              Checking browser passkey support...
            {:else if stepUpResolution.kind === "blocked"}
              No step-up verification method is available in this browser.
            {:else if stepUpResolution.method === "passkey"}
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
        Verify with {stepUpLabel} & Grant
      </Button>
    </SurfaceCard>
  </div>
</section>

{#if stepUpModalState.kind === "loaded"}
  {@const StepUpModalView = stepUpModalState.component}
  <StepUpModalView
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
    passkeyEnrollment={data.passkeyEnrollment}
    {totpEnabled}
    initialMethod={preferredStepUp}
    onConfirm={handleConfirmStepUp}
    onClose={closePendingAction}
  />
{:else if pendingAction !== null}
  <LazyDialogFallback
    label="verification dialog"
    mode={stepUpModalState.kind === "failed" ? "failed" : "loading"}
    onClose={closePendingAction}
    onRetry={stepUpModalLoader.retry}
  />
{/if}
