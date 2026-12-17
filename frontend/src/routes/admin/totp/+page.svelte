<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    AdminSubNav,
    AlertBanner,
    Button,
    CopyButton,
    PageHeader,
    SectionHeading,
    SelectInput,
    StatusBadge,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import { encodeQrSvg } from "$lib/qr";
  import type { ActionData, PageData } from "./$types";

  type EnrollmentData = NonNullable<NonNullable<ActionData>["enrollment"]>;

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let persistedEnrollment = $state<EnrollmentData | null>(null);
  let removeSecondFactorKind = $state<"totp" | "recovery">("totp");
  let enrolling = $state(false);
  let confirming = $state(false);
  let removing = $state(false);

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
</script>

<div class="mx-auto max-w-3xl space-y-6">
  <PageHeader title="Two-Factor Authentication (TOTP)">
    Protect password sign-ins and sensitive actions with an authenticator app.
    {#snippet status()}
      <div class="flex flex-col items-start gap-2.5 sm:items-end">
        <StatusBadge
          tone={totpEnabled ? "ok" : "neutral"}
          label={totpEnabled ? "TOTP enabled" : "TOTP not enabled"}
          size="sm"
          live={false}
        />
        <AdminSubNav current="/admin/totp" />
      </div>
    {/snippet}
  </PageHeader>

  {#if form?.recoveryCodes}
    <SurfaceCard as="section" class="space-y-4 border-status-ok-border bg-status-ok-bg">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <SectionHeading title="TOTP Enabled — Recovery Codes" />
          <p class="mt-1 text-xs text-status-ok-text">
            Save these one-time recovery codes now. They will not be displayed again.
          </p>
        </div>
        <CopyButton
          value={form.recoveryCodes.join("\n")}
          label="Copy all"
          statusMessage="Recovery codes copied"
          errorMessage="Could not copy recovery codes"
          class="inline-flex min-h-9 items-center rounded-control border border-status-ok-border
                 bg-status-ok-bg px-3.5 py-1.5 text-xs font-medium text-status-ok-text
                 transition-colors hover:border-status-ok-dot/60"
        />
      </div>

      <ul class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {#each form.recoveryCodes as code (code)}
          <li
            class="rounded-control border border-status-ok-border bg-canvas/80 px-3 py-2
                   text-center font-mono text-xs tracking-wider text-fg-primary"
          >
            {code}
          </li>
        {/each}
      </ul>
    </SurfaceCard>
  {/if}

  <SurfaceCard as="section" class="space-y-5">
    <div>
      <SectionHeading title="Enroll Authenticator App" />
      <p class="mt-1 text-xs text-fg-secondary">
        Generate a TOTP secret and confirm with your password and first 6-digit code.
      </p>
    </div>

    {#if form?.enrolError}
      <AlertBanner tone={form.alreadyEnabled ? "warning" : "error"} role="alert">
        {form.enrolError}
      </AlertBanner>
    {/if}

    <form
      method="POST"
      action="?/enrol"
      use:enhance={() => {
        enrolling = true;
        return async ({ update }) => {
          enrolling = false;
          await update();
        };
      }}
    >
      <Button type="submit" variant="primary" disabled={enrolling}>
        {enrolling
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
              <span
                class="block text-[11px] font-semibold uppercase tracking-wider text-fg-secondary"
              >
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
            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
                  Secret Key (Base32)
                </span>
                <CopyButton
                  value={activeEnrollment.secret}
                  label="Copy secret"
                  statusMessage="Secret key copied"
                  errorMessage="Could not copy secret key"
                  class="inline-flex min-h-9 items-center rounded-control px-2 text-xs font-medium
                         text-accent transition-colors hover:bg-surface-elevated
                         hover:text-accent-hover"
                />
              </div>
              <div
                class="break-all rounded-control border border-border-subtle bg-canvas px-3 py-2
                       font-mono text-sm tracking-widest text-accent-hover"
              >
                {activeEnrollment.secret}
              </div>
            </div>
          {/if}

          <div class="space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <span class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
                otpauth URI
              </span>
              <CopyButton
                value={activeEnrollment.otpauthUri}
                label="Copy URI"
                statusMessage="otpauth URI copied"
                errorMessage="Could not copy otpauth URI"
                class="inline-flex min-h-9 items-center rounded-control px-2 text-xs font-medium
                       text-accent transition-colors hover:bg-surface-elevated
                       hover:text-accent-hover"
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
          use:enhance={() => {
            confirming = true;
            return async ({ update }) => {
              confirming = false;
              await update();
            };
          }}
          class="space-y-4 border-t border-border-subtle pt-4"
        >
          <TextInput
            id="confirmPassword"
            name="password"
            type="password"
            label="Current Password"
            required
            autocomplete="current-password"
          />

          <TextInput
            id="totpCode"
            name="totpCode"
            type="text"
            label="6-Digit Authenticator Code"
            required
            mono
            inputmode="numeric"
            autocomplete="one-time-code"
            placeholder="123456"
          />

          <Button type="submit" variant="success" disabled={confirming}>
            {confirming ? "Confirming..." : "Confirm & Enable TOTP"}
          </Button>
        </form>
      </div>
    {/if}
  </SurfaceCard>

  <SurfaceCard as="section" class="space-y-4">
    <div>
      <SectionHeading title="Remove TOTP" />
      <p class="mt-1 text-xs text-fg-secondary">
        Disable two-factor authentication using your password and a valid TOTP or recovery code.
      </p>
    </div>

    {#if form?.removeError}
      <AlertBanner tone="error">{form.removeError}</AlertBanner>
    {/if}

    {#if form?.removed}
      <AlertBanner tone="ok">TOTP has been removed from your account.</AlertBanner>
    {/if}

    <form
      method="POST"
      action="?/remove"
      use:enhance={() => {
        removing = true;
        return async ({ update }) => {
          removing = false;
          await update();
        };
      }}
      class="space-y-4"
    >
      <TextInput
        id="removePassword"
        name="password"
        type="password"
        label="Current Password"
        required
        autocomplete="current-password"
      />

      <div class="grid gap-4 sm:grid-cols-2">
        <SelectInput
          id="removeSecondFactorKind"
          name="secondFactorKind"
          label="Verification Method"
          bind:value={removeSecondFactorKind}
        >
          <option value="totp">Authenticator code (TOTP)</option>
          <option value="recovery">One-time recovery code</option>
        </SelectInput>

        <TextInput
          id="removeSecondFactorCode"
          name="secondFactorCode"
          type="text"
          label={removeSecondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
          required
          mono
          autocomplete={removeSecondFactorKind === "totp" ? "one-time-code" : "off"}
          placeholder={removeSecondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
        />
      </div>

      <Button type="submit" variant="destructive" disabled={removing}>
        {removing ? "Removing TOTP..." : "Remove TOTP"}
      </Button>
    </form>
  </SurfaceCard>
</div>
