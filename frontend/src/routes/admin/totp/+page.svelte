<script lang="ts">
  import { enhance } from "$app/forms";
  import {
    AdminSubNav,
    AlertBanner,
    Button,
    PageHeader,
    SectionHeading,
    SelectInput,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import { onDestroy } from "svelte";
  import type { ActionData } from "./$types";

  type EnrollmentData = NonNullable<NonNullable<ActionData>["enrollment"]>;

  let { form }: { form: ActionData } = $props();

  let enrollment = $state<EnrollmentData | null>(null);
  let removeSecondFactorKind = $state<"totp" | "recovery">("totp");
  let enrolling = $state(false);
  let confirming = $state(false);
  let removing = $state(false);
  let copiedLabel = $state<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    if (form?.enrollment) {
      enrollment = form.enrollment;
    } else if (form?.recoveryCodes || form?.removed || form?.alreadyEnabled) {
      enrollment = null;
    }
    if (form?.removeSecondFactorKind) {
      removeSecondFactorKind = form.removeSecondFactorKind;
    }
  });

  onDestroy(() => {
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });

  async function copyText(label: string, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      copiedLabel = label;
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        if (copiedLabel === label) {
          copiedLabel = null;
        }
        copyTimer = null;
      }, 2_000);
    } catch {
      copiedLabel = null;
    }
  }
</script>

<div class="mx-auto max-w-3xl space-y-6">
  <PageHeader title="Two-Factor Authentication (TOTP)">
    Protect password sign-ins and sensitive actions with an authenticator app.
    {#snippet status()}
      <AdminSubNav current="/admin/totp" />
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
        <Button
          type="button"
          variant="success"
          size="sm"
          onclick={() => copyText("recovery", form.recoveryCodes.join("\n"))}
        >
          {copiedLabel === "recovery" ? "Copied" : "Copy all"}
        </Button>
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
          : enrollment
            ? "Generate a new secret"
            : "Start TOTP enrollment"}
      </Button>
    </form>

    {#if enrollment}
      <div class="space-y-4 border-t border-border-subtle pt-5">
        <div class="space-y-3">
          {#if enrollment.secret}
            <div class="space-y-1.5">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
                  Secret Key (Base32)
                </span>
                <button
                  type="button"
                  onclick={() => copyText("secret", enrollment?.secret ?? "")}
                  class="rounded-control text-xs font-medium text-accent transition-colors
                         hover:text-accent-hover"
                >
                  {copiedLabel === "secret" ? "Copied" : "Copy secret"}
                </button>
              </div>
              <div
                class="break-all rounded-control border border-border-subtle bg-canvas px-3 py-2
                       font-mono text-sm tracking-widest text-accent-hover"
              >
                {enrollment.secret}
              </div>
            </div>
          {/if}

          <div class="space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <span class="text-[11px] font-semibold uppercase tracking-wider text-fg-secondary">
                otpauth URI
              </span>
              <button
                type="button"
                onclick={() => copyText("uri", enrollment?.otpauthUri ?? "")}
                class="rounded-control text-xs font-medium text-accent transition-colors
                       hover:text-accent-hover"
              >
                {copiedLabel === "uri" ? "Copied" : "Copy URI"}
              </button>
            </div>
            <div
              class="break-all rounded-control border border-border-subtle bg-canvas px-3 py-2
                     font-mono text-xs text-fg-secondary"
            >
              {enrollment.otpauthUri}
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
      <AlertBanner tone="success">TOTP has been removed from your account.</AlertBanner>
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
