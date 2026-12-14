<script lang="ts">
  import { enhance } from "$app/forms";
  import { CopyButton, FormField, SelectField, TextInput } from "$lib/components/ui";
  import { encodeQrSvg } from "$lib/qr";
  import type { ActionData, PageData } from "./$types";

  type EnrollmentData = NonNullable<NonNullable<ActionData>["enrollment"]>;

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let persistedEnrollment = $state<EnrollmentData | null>(null);
  const enrollment = $derived.by((): EnrollmentData | null => {
    if (form?.enrollment) {
      return form.enrollment;
    }
    if (form?.recoveryCodes || form?.removed || form?.alreadyEnabled) {
      return null;
    }
    return persistedEnrollment;
  });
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
    form?.recoveryCodes || form?.removed || form?.alreadyEnabled
      ? null
      : (enrollment ?? form?.enrollment ?? null),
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
    if (form?.enrollment) {
      persistedEnrollment = form.enrollment;
    } else if (form?.recoveryCodes || form?.removed || form?.alreadyEnabled) {
      persistedEnrollment = null;
    }
    if (form?.removeSecondFactorKind) {
      removeSecondFactorKind = form.removeSecondFactorKind;
    }
  });
</script>

<section class="mx-auto max-w-2xl space-y-8">
  <div class="flex flex-wrap items-start justify-between gap-4">
    <div>
      <div class="flex flex-wrap items-center gap-2.5">
        <h1 class="text-2xl font-semibold tracking-tight">Two-Factor Authentication (TOTP)</h1>
        <span
          class={totpEnabled
            ? "inline-flex items-center gap-1.5 rounded border border-emerald-500/40 " +
              "bg-emerald-950/50 px-2 py-0.5 font-mono text-xs text-emerald-300"
            : "inline-flex items-center gap-1.5 rounded border border-zinc-700 bg-zinc-900 " +
              "px-2 py-0.5 font-mono text-xs text-zinc-400"}
        >
          <span
            aria-hidden="true"
            class={totpEnabled
              ? "h-1.5 w-1.5 rounded-full bg-emerald-400"
              : "h-1.5 w-1.5 rounded-full bg-zinc-500"}
          ></span>
          {totpEnabled ? "TOTP enabled" : "TOTP not enabled"}
        </span>
      </div>
      <p class="mt-1 text-sm text-zinc-400">
        Protect password sign-ins and sensitive actions with an authenticator app.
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
        aria-current="page"
        class="rounded border border-amber-400/50 bg-amber-400/10 px-3 py-1.5 font-medium
               text-amber-300"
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

  {#if form?.recoveryCodes}
    <div class="space-y-4 rounded-lg border border-emerald-500/40 bg-emerald-950/30 p-6">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 class="text-base font-semibold text-emerald-200">TOTP Enabled — Recovery Codes</h2>
          <p class="mt-1 text-xs text-emerald-300/80">
            Save these one-time recovery codes now. They will not be displayed again.
          </p>
        </div>
        <CopyButton
          value={form.recoveryCodes.join("\n")}
          label="Copy all"
          statusMessage="Recovery codes copied"
          errorMessage="Could not copy recovery codes"
          class="rounded border border-emerald-500/40 bg-emerald-900/40 px-3 py-1.5 text-xs
                 font-medium text-emerald-200 hover:bg-emerald-900/70"
        />
      </div>

      <ul class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        {#each form.recoveryCodes as code (code)}
          <li
            class="rounded border border-emerald-500/20 bg-zinc-950/80 px-3 py-2 text-center
                   font-mono text-xs tracking-wider text-zinc-100"
          >
            {code}
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  <div class="space-y-5 rounded-lg border border-zinc-800 bg-zinc-900/50 p-6">
    <div>
      <h2 class="text-base font-semibold tracking-tight">Enroll Authenticator App</h2>
      <p class="mt-1 text-xs text-zinc-400">
        Generate a TOTP secret and confirm with your password and first 6-digit code.
      </p>
    </div>

    {#if form?.enrolError}
      <div
        role="alert"
        class={form.alreadyEnabled
          ? "rounded-lg border border-amber-500/40 bg-amber-950/40 px-4 py-3 text-sm text-amber-200"
          : "rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"}
      >
        {form.enrolError}
      </div>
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
      <button
        type="submit"
        disabled={enrolling}
        class="rounded bg-amber-400 px-4 py-2 text-sm font-semibold text-zinc-950
               transition-colors hover:bg-amber-300 disabled:opacity-60"
      >
        {enrolling
          ? "Starting enrollment..."
          : activeEnrollment
            ? "Generate a new secret"
            : "Start TOTP enrollment"}
      </button>
    </form>

    {#if activeEnrollment}
      <div class="space-y-4 border-t border-zinc-800 pt-5">
        <div class="space-y-3">
          {#if qr}
            <div class="space-y-2">
              <span class="block text-xs font-medium uppercase tracking-wider text-zinc-400">
                Scan QR Code
              </span>
              <div class="inline-block rounded-lg bg-white p-3">
                <svg
                  role="img"
                  aria-label="Authenticator app QR code"
                  viewBox={`0 0 ${qr.size} ${qr.size}`}
                  class="h-44 w-44"
                  shape-rendering="crispEdges"
                >
                  <rect width={qr.size} height={qr.size} fill="#ffffff" />
                  <path d={qr.path} fill="#000000" />
                </svg>
              </div>
            </div>
          {/if}

          {#if activeEnrollment.secret}
            <div class="space-y-1">
              <div class="flex items-center justify-between gap-2">
                <span class="text-xs font-medium uppercase tracking-wider text-zinc-400">
                  Secret Key (Base32)
                </span>
                <CopyButton
                  value={activeEnrollment.secret}
                  label="Copy secret"
                  statusMessage="Secret key copied"
                  errorMessage="Could not copy secret key"
                  class="inline-flex min-h-9 items-center rounded px-2 text-xs font-medium
                         text-amber-400 transition-colors hover:bg-zinc-800/60 hover:text-amber-300"
                />
              </div>
              <div
                class="break-all rounded border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono
                       text-sm tracking-widest text-amber-300"
              >
                {activeEnrollment.secret}
              </div>
            </div>
          {/if}

          <div class="space-y-1">
            <div class="flex items-center justify-between gap-2">
              <span class="text-xs font-medium uppercase tracking-wider text-zinc-400">
                otpauth URI
              </span>
              <CopyButton
                value={activeEnrollment.otpauthUri}
                label="Copy URI"
                statusMessage="otpauth URI copied"
                errorMessage="Could not copy otpauth URI"
                class="inline-flex min-h-9 items-center rounded px-2 text-xs font-medium
                       text-amber-400 transition-colors hover:bg-zinc-800/60 hover:text-amber-300"
              />
            </div>
            <div
              class="break-all rounded border border-zinc-800 bg-zinc-950 px-3 py-2 font-mono
                     text-xs text-zinc-300"
            >
              {activeEnrollment.otpauthUri}
            </div>
          </div>
        </div>

        {#if form?.confirmError}
          <div
            role="alert"
            class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm
                   text-rose-200"
          >
            {form.confirmError}
          </div>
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
          class="space-y-4 border-t border-zinc-800 pt-4"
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

          <button
            type="submit"
            disabled={confirming}
            class="rounded bg-emerald-500 px-4 py-2 text-sm font-semibold text-zinc-950
                   transition-colors hover:bg-emerald-400 disabled:opacity-60"
          >
            {confirming ? "Confirming..." : "Confirm & Enable TOTP"}
          </button>
        </form>
      </div>
    {/if}
  </div>

  <div class="space-y-4 rounded-lg border border-zinc-800 bg-zinc-900/40 p-6">
    <div>
      <h2 class="text-base font-semibold tracking-tight">Remove TOTP</h2>
      <p class="mt-1 text-xs text-zinc-400">
        Disable two-factor authentication using your password and a valid TOTP or recovery code.
      </p>
    </div>

    {#if form?.removeError}
      <div
        role="alert"
        class="rounded-lg border border-rose-500/40 bg-rose-950/50 px-4 py-3 text-sm text-rose-200"
      >
        {form.removeError}
      </div>
    {/if}

    {#if form?.removed}
      <div
        role="status"
        class="rounded-lg border border-emerald-500/40 bg-emerald-950/40 px-4 py-3 text-sm
               text-emerald-200"
      >
        TOTP has been removed from your account.
      </div>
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
      <FormField for="removePassword" label="Current Password">
        <TextInput
          id="removePassword"
          name="password"
          type="password"
          required
          autocomplete="current-password"
        />
      </FormField>

      <div class="grid gap-4 sm:grid-cols-2">
        <FormField for="removeSecondFactorKind" label="Verification Method">
          <SelectField
            id="removeSecondFactorKind"
            name="secondFactorKind"
            bind:value={removeSecondFactorKind}
          >
            <option value="totp">Authenticator code (TOTP)</option>
            <option value="recovery">One-time recovery code</option>
          </SelectField>
        </FormField>

        <FormField
          for="removeSecondFactorCode"
          label={removeSecondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
        >
          <TextInput
            id="removeSecondFactorCode"
            name="secondFactorCode"
            type="text"
            required
            mono
            autocomplete={removeSecondFactorKind === "totp" ? "one-time-code" : "off"}
            placeholder={removeSecondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
          />
        </FormField>
      </div>

      <button
        type="submit"
        disabled={removing}
        class="rounded border border-rose-500/40 bg-rose-500/10 px-4 py-2 text-sm font-medium
               text-rose-300 transition-colors hover:bg-rose-500/20 disabled:opacity-60"
      >
        {removing ? "Removing TOTP..." : "Remove TOTP"}
      </button>
    </form>
  </div>
</section>
