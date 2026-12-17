<script lang="ts">
  import { enhance } from "$app/forms";
  import { goto } from "$app/navigation";
  import {
    AlertBanner,
    Button,
    PageHeader,
    SelectInput,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import {
    getPasskeyAssertion,
    isWebAuthnSupported,
    readJsonResponse,
    type PasskeyAssertOptions,
  } from "$lib/webauthn";
  import { onMount } from "svelte";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let secondFactorKind = $state<"none" | "totp" | "recovery">("none");
  let submitting = $state(false);
  let passkeySupported = $state(false);
  let passkeyBusy = $state(false);
  let passkeyError = $state<string | null>(null);

  $effect(() => {
    if (form?.secondFactorKind) {
      secondFactorKind = form.secondFactorKind;
    }
  });

  onMount(() => {
    passkeySupported = isWebAuthnSupported();
  });

  async function handlePasskeySignIn() {
    passkeyError = null;
    passkeyBusy = true;
    try {
      const beginRes = await fetch("/login/passkey/begin", {
        method: "POST",
        headers: { accept: "application/json" },
      });
      const beginData = await readJsonResponse<PasskeyAssertOptions>(
        beginRes,
        "Could not start passkey sign-in.",
      );

      const assertion = await getPasskeyAssertion(beginData);
      const finishRes = await fetch("/login/passkey/finish", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          accept: "application/json",
        },
        body: JSON.stringify({ assertion, next: data.next }),
      });
      const finishData = await readJsonResponse<{ redirectTo?: unknown }>(
        finishRes,
        "Passkey sign-in failed.",
      );
      const redirectTo =
        typeof finishData.redirectTo === "string" &&
        finishData.redirectTo.startsWith("/") &&
        !finishData.redirectTo.startsWith("//")
          ? finishData.redirectTo
          : "/";
      await goto(redirectTo, { invalidateAll: true });
    } catch (caught) {
      passkeyError = caught instanceof Error ? caught.message : String(caught);
    } finally {
      passkeyBusy = false;
    }
  }
</script>

<div class="mx-auto max-w-[460px] space-y-4 py-8">
  <PageHeader title="Admin Sign In" compact>
    Sign in with an account created via
    <code
      class="mx-0.5 rounded-control border border-border-default bg-surface-subtle px-1.5 py-0.5
             font-mono text-xs text-fg-primary"
    >
      garimpo admin create
    </code>.
  </PageHeader>

  {#if form?.error}
    <AlertBanner tone="error">{form.error}</AlertBanner>
  {/if}

  {#if passkeyError}
    <AlertBanner tone="error">{passkeyError}</AlertBanner>
  {/if}

  <SurfaceCard as="section">
    <form
      method="POST"
      use:enhance={() => {
        submitting = true;
        return async ({ update }) => {
          submitting = false;
          await update();
        };
      }}
      class="space-y-5"
    >
      <input type="hidden" name="next" value={data.next} />

      <TextInput
        id="email"
        name="email"
        type="email"
        label="Email"
        required
        autocomplete="username"
        value={form?.email ?? ""}
        placeholder="admin@example.com"
      />

      <TextInput
        id="password"
        name="password"
        type="password"
        label="Password"
        required
        autocomplete="current-password"
      />

      <div class="space-y-3 border-t border-border-subtle pt-5">
        <SelectInput
          id="secondFactorKind"
          name="secondFactorKind"
          label="Second Factor (if TOTP is enabled)"
          bind:value={secondFactorKind}
        >
          <option value="none">None</option>
          <option value="totp">Authenticator code (TOTP)</option>
          <option value="recovery">One-time recovery code</option>
        </SelectInput>

        {#if secondFactorKind !== "none"}
          <TextInput
            id="secondFactorCode"
            name="secondFactorCode"
            type="text"
            label={secondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
            required
            mono
            autocomplete={secondFactorKind === "totp" ? "one-time-code" : "off"}
            inputmode={secondFactorKind === "totp" ? "numeric" : "text"}
            placeholder={secondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
          />
        {/if}
      </div>

      <div class="pt-1">
        <Button type="submit" variant="primary" fullWidth disabled={submitting || passkeyBusy}>
          {submitting ? "Signing in..." : "Sign in"}
        </Button>
      </div>
    </form>
  </SurfaceCard>

  {#if passkeySupported}
    <SurfaceCard as="section" padding="sm">
      <div class="flex items-center justify-between gap-4">
        <div>
          <h2 class="text-sm font-medium text-fg-primary">Passkey</h2>
          <p class="mt-1 text-xs leading-relaxed text-fg-secondary">
            Authenticate directly with a registered security key.
          </p>
        </div>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          class="shrink-0"
          onclick={handlePasskeySignIn}
          disabled={passkeyBusy || submitting}
        >
          {passkeyBusy ? "Waiting..." : "Sign in with passkey"}
        </Button>
      </div>
    </SurfaceCard>
  {/if}
</div>
