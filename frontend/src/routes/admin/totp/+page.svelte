<script lang="ts">
  import { enhance } from "$app/forms";
  import SecondFactorFields from "$lib/components/SecondFactorFields.svelte";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import FormField from "$lib/components/ui/FormField.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import StatusBadge from "$lib/components/ui/StatusBadge.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import { createGuardedEnhance } from "$lib/form-submit";
  import { assertInvariant } from "$lib/invariant";
  import { encodeQrSvg } from "$lib/qr";
  import { tick } from "svelte";
  import type { ActionData, PageData } from "./$types";

  type EnrollmentData = NonNullable<NonNullable<ActionData>["enrollment"]>;
  type PendingTotpAction = "idle" | "enrolling" | "confirming" | "removing";
  type ActiveTotpAction = Exclude<PendingTotpAction, "idle">;

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let persistedEnrollment = $state.raw<EnrollmentData | null>(null);
  let lastFocusedEnrollment: EnrollmentData | null = null;
  let lastFocusedRecoveryForm: ActionData = null;
  let lastFocusedRemovedForm: ActionData = null;
  let removeSecondFactorKind = $state<"totp" | "recovery">("totp");
  let pendingAction = $state<PendingTotpAction>("idle");

  function createTotpEnhance(action: ActiveTotpAction) {
    assertInvariant(
      action === "enrolling" || action === "confirming" || action === "removing",
      `unknown ActiveTotpAction ${String(action)}`,
    );
    return createGuardedEnhance({
      isPending: () => pendingAction !== "idle",
      onStart: () => {
        pendingAction = action;
      },
      onFinish: () => {
        assertInvariant(pendingAction === action, `createTotpEnhance must own ${action} state`);
        pendingAction = "idle";
      },
      updateOptions: { refreshAll: true },
    });
  }

  const enrolEnhance = createTotpEnhance("enrolling");
  const confirmEnhance = createTotpEnhance("confirming");
  const removeEnhance = createTotpEnhance("removing");

  const totpEnabled = $derived(
    form?.removed
      ? false
      : form?.recoveryCodes || form?.alreadyEnabled
        ? true
        : Boolean(data?.totpEnabled),
  );
  const activeEnrollment = $derived(
    totpEnabled || form?.removed ? null : (form?.enrollment ?? persistedEnrollment),
  );
  const qr = $derived.by(() => {
    if (!activeEnrollment?.otpauthUri) {
      return null;
    }
    try {
      return encodeQrSvg(activeEnrollment.otpauthUri);
    } catch {
      return null;
    }
  });

  $effect(() => {
    if (totpEnabled || form?.removed) {
      persistedEnrollment = null;
    } else if (form?.enrollment) {
      persistedEnrollment = form.enrollment;
    }
    if (form?.removeSecondFactorKind) {
      removeSecondFactorKind = form.removeSecondFactorKind;
    }
  });

  $effect(() => {
    const current = activeEnrollment;
    if (current === null) {
      lastFocusedEnrollment = null;
      return;
    }
    if (current === lastFocusedEnrollment) {
      return;
    }
    lastFocusedEnrollment = current;
    let cancelled = false;
    void tick().then(() => {
      if (!cancelled && activeEnrollment === current && typeof document !== "undefined") {
        document.getElementById("confirmPassword")?.focus();
      }
    });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    const currentForm = form;
    if (!currentForm?.recoveryCodes) {
      lastFocusedRecoveryForm = null;
      return;
    }
    if (currentForm === lastFocusedRecoveryForm) {
      return;
    }
    lastFocusedRecoveryForm = currentForm;
    let cancelled = false;
    void tick().then(() => {
      if (!cancelled && form === currentForm && typeof document !== "undefined") {
        document.getElementById("copyRecoveryCodes")?.focus();
      }
    });
    return () => {
      cancelled = true;
    };
  });

  $effect(() => {
    const currentForm = form;
    if (!currentForm?.removed || pendingAction !== "idle") {
      if (!currentForm?.removed) {
        lastFocusedRemovedForm = null;
      }
      return;
    }
    if (currentForm === lastFocusedRemovedForm) {
      return;
    }
    lastFocusedRemovedForm = currentForm;
    let cancelled = false;
    void tick().then(() => {
      if (
        !cancelled &&
        form === currentForm &&
        !totpEnabled &&
        pendingAction === "idle" &&
        typeof document !== "undefined"
      ) {
        document.getElementById("startTotpEnrollment")?.focus();
      }
    });
    return () => {
      cancelled = true;
    };
  });
</script>

<div class="mx-auto max-w-2xl space-y-6">
  {#if form?.recoveryCodes}
    <SurfaceCard as="section" padding="md" class="space-y-4 border-status-ok-border">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="space-y-1">
          <SectionHeading title="TOTP Enabled — Recovery Codes" level="h2" />
          <p class="text-xs text-status-ok-text">
            Save these one-time recovery codes now. They will not be displayed again.
          </p>
        </div>
        <CopyButton
          id="copyRecoveryCodes"
          value={form.recoveryCodes.join("\n")}
          label="Copy all"
          statusMessage="Recovery codes copied"
          errorMessage="Could not copy recovery codes"
          variant="success"
          size="sm"
        />
      </div>

      <ul class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {#each form.recoveryCodes as code (code)}
          <li
            class="rounded-control border border-status-ok-border bg-canvas px-3 py-2 text-center
                   font-mono text-xs tracking-wider text-fg-primary"
          >
            {code}
          </li>
        {/each}
      </ul>
    </SurfaceCard>
  {/if}

  {#if form?.removed}
    <AlertBanner tone="ok">TOTP has been removed from your account.</AlertBanner>
  {/if}

  {#if !totpEnabled}
    <SurfaceCard as="section" padding="md" class="space-y-5">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="space-y-1">
          <SectionHeading title="Enroll Authenticator App" level="h2" />
          <p class="text-xs text-fg-secondary">
            Generate a TOTP secret and confirm with your password and first 6-digit code.
          </p>
        </div>
        <StatusBadge tone="neutral" label="TOTP not enabled" size="sm" live={false} />
      </div>

      {#if form?.enrolError}
        <AlertBanner tone="error" role="alert">{form.enrolError}</AlertBanner>
      {/if}

      {#if form?.removeError}
        <AlertBanner tone="error">{form.removeError}</AlertBanner>
      {/if}

      <form method="POST" action="?/enrol" use:enhance={enrolEnhance}>
        <Button
          id="startTotpEnrollment"
          type="submit"
          variant={activeEnrollment ? "secondary" : "primary"}
          disabled={pendingAction !== "idle"}
        >
          {pendingAction === "enrolling"
            ? "Starting enrollment..."
            : activeEnrollment
              ? "Generate a new secret"
              : "Start TOTP enrollment"}
        </Button>
      </form>

      {#if activeEnrollment}
        <div class="space-y-4 border-t border-border-subtle pt-5">
          <div class="space-y-3">
            {#if qr}
              <div class="space-y-2">
                <span class="block text-xs font-medium tracking-wider uppercase text-fg-secondary">
                  Scan QR Code
                </span>
                <div class="inline-block max-w-full rounded-lg bg-white p-3">
                  <svg
                    role="img"
                    aria-label="Authenticator app QR code"
                    viewBox={`0 0 ${qr.size} ${qr.size}`}
                    width={Math.max(176, qr.size * 3)}
                    class="h-auto max-w-full"
                    shape-rendering="crispEdges"
                  >
                    <rect width={qr.size} height={qr.size} fill="#ffffff" />
                    <path d={qr.path} fill="#000000" />
                  </svg>
                </div>
              </div>
            {:else}
              <AlertBanner tone="warning" role="alert">
                Could not generate a QR code. Use the setup details below.
              </AlertBanner>
            {/if}

            {#if activeEnrollment.secret}
              <div class="space-y-1">
                <div class="flex items-center justify-between gap-2">
                  <span class="text-xs font-medium tracking-wider uppercase text-fg-secondary">
                    Secret Key (Base32)
                  </span>
                  <CopyButton
                    value={activeEnrollment.secret}
                    label="Copy secret"
                    statusMessage="Secret key copied"
                    errorMessage="Could not copy secret key"
                    variant="secondary"
                    size="sm"
                    class="font-mono"
                  />
                </div>
                <div
                  class="break-all rounded-control border border-border-subtle bg-canvas px-3 py-2
                         font-mono text-sm tracking-widest text-fg-primary"
                >
                  {activeEnrollment.secret}
                </div>
              </div>
            {/if}

            <div class="space-y-1">
              <div class="flex items-center justify-between gap-2">
                <span class="text-xs font-medium tracking-wider uppercase text-fg-secondary">
                  otpauth URI
                </span>
                <CopyButton
                  value={activeEnrollment.otpauthUri}
                  label="Copy URI"
                  statusMessage="otpauth URI copied"
                  errorMessage="Could not copy otpauth URI"
                  variant="secondary"
                  size="sm"
                  class="font-mono"
                />
              </div>
              <div
                class="break-all rounded-control border border-border-subtle bg-canvas px-3 py-2
                       font-mono text-xs text-fg-secondary"
              >
                {activeEnrollment.otpauthUri}
              </div>
            </div>
          </div>

          {#if form?.confirmError}
            <AlertBanner tone="error">{form.confirmError}</AlertBanner>
          {/if}

          <form
            method="POST"
            action="?/confirm"
            use:enhance={confirmEnhance}
            class="space-y-4 border-t border-border-subtle pt-4"
          >
            <FormField for="confirmPassword" label="Current Password">
              <TextInput
                id="confirmPassword"
                name="password"
                type="password"
                required
                autocomplete="current-password"
              />
            </FormField>

            <FormField for="totpCode" label="6-Digit Authenticator Code">
              <TextInput
                id="totpCode"
                name="totpCode"
                type="text"
                required
                mono
                inputmode="numeric"
                autocomplete="one-time-code"
                placeholder="123456"
              />
            </FormField>

            <Button type="submit" variant="primary" disabled={pendingAction !== "idle"}>
              {pendingAction === "confirming" ? "Confirming..." : "Confirm & Enable TOTP"}
            </Button>
          </form>
        </div>
      {/if}
    </SurfaceCard>
  {:else}
    <SurfaceCard as="section" padding="md" class="space-y-4">
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="space-y-1">
          <SectionHeading title="Remove TOTP" level="h2" />
          <p class="text-xs text-fg-secondary">
            Disable two-factor authentication using your password and a valid TOTP or recovery code.
          </p>
        </div>
        <StatusBadge tone="ok" label="TOTP enabled" size="sm" live={false} />
      </div>

      {#if form?.enrolError}
        <AlertBanner tone={form.alreadyEnabled ? "warning" : "error"} role="alert">
          {form.enrolError}
        </AlertBanner>
      {/if}

      {#if form?.confirmError}
        <AlertBanner tone="error">{form.confirmError}</AlertBanner>
      {/if}

      {#if form?.removeError}
        <AlertBanner tone="error">{form.removeError}</AlertBanner>
      {/if}

      <form method="POST" action="?/remove" use:enhance={removeEnhance} class="space-y-4">
        <FormField for="removePassword" label="Current Password">
          <TextInput
            id="removePassword"
            name="password"
            type="password"
            required
            autocomplete="current-password"
          />
        </FormField>

        <SecondFactorFields
          kindId="removeSecondFactorKind"
          codeId="removeSecondFactorCode"
          kindName="secondFactorKind"
          codeName="secondFactorCode"
          layout="grid"
          kindLabel="Verification Method"
          bind:kind={removeSecondFactorKind}
        />

        <Button type="submit" variant="danger" disabled={pendingAction !== "idle"}>
          {pendingAction === "removing" ? "Removing TOTP..." : "Remove TOTP"}
        </Button>
      </form>
    </SurfaceCard>
  {/if}
</div>
