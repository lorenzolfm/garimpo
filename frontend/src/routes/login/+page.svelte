<script lang="ts">
  import { enhance } from "$app/forms";
  import { goto } from "$app/navigation";
  import { resolveLoginError, resolveLoginPasskeyCard, type PendingLoginAuth } from "$lib/auth-ui";
  import {
    AlertBanner,
    Button,
    FormField,
    PageHeader,
    SectionHeading,
    SelectInput,
    SurfaceCard,
    TextInput,
  } from "$lib/components/ui";
  import type { WebAuthnSupport } from "$lib/step-up";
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
  let pendingAuth = $state<PendingLoginAuth>("idle");
  let webauthnSupport = $state<WebAuthnSupport>("checking");
  let dismissedForm = $state.raw<ActionData>(null);
  let passkeyError = $state<string | null>(null);

  const loginError = $derived(resolveLoginError(form, dismissedForm, passkeyError));
  const passkeyCard = $derived(resolveLoginPasskeyCard(webauthnSupport, pendingAuth));

  $effect(() => {
    if (form?.secondFactorKind) {
      secondFactorKind = form.secondFactorKind;
    }
  });

  onMount(() => {
    webauthnSupport = isWebAuthnSupported() ? "supported" : "unsupported";
  });

  async function handlePasskeySignIn() {
    if (webauthnSupport !== "supported" || pendingAuth !== "idle") {
      return;
    }
    dismissedForm = form;
    passkeyError = null;
    pendingAuth = "passkey";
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
      const message = caught instanceof Error ? caught.message : String(caught);
      passkeyError = message || "Passkey sign-in failed.";
    } finally {
      pendingAuth = "idle";
    }
  }
</script>

<div class="mx-auto max-w-md space-y-6">
  <PageHeader title="Admin Sign In">
    Sign in with an account created via
    <code
      class="rounded-control border border-border-subtle bg-surface-header px-1.5 py-0.5 font-mono
             text-xs text-fg-primary"
    >
      garimpo admin create
    </code>.
  </PageHeader>

  {#if loginError.kind !== "none"}
    <AlertBanner tone="error">{loginError.message}</AlertBanner>
  {/if}

  <SurfaceCard as="section" padding="md">
    <form
      method="POST"
      use:enhance={({ cancel }) => {
        if (pendingAuth !== "idle") {
          cancel();
          return;
        }
        dismissedForm = form;
        passkeyError = null;
        pendingAuth = "password";
        return async ({ update }) => {
          try {
            await update();
          } finally {
            pendingAuth = "idle";
          }
        };
      }}
      class="space-y-4"
    >
      <input type="hidden" name="next" value={data.next} />

      <FormField for="email" label="Email">
        <TextInput
          id="email"
          name="email"
          type="email"
          required
          autocomplete="username"
          value={form?.email ?? ""}
          placeholder="admin@example.com"
        />
      </FormField>

      <FormField for="password" label="Password">
        <TextInput
          id="password"
          name="password"
          type="password"
          required
          autocomplete="current-password"
        />
      </FormField>

      <div class="space-y-2 border-t border-border-subtle pt-4">
        <FormField for="secondFactorKind" label="Second Factor (if TOTP is enabled)">
          <SelectInput id="secondFactorKind" name="secondFactorKind" bind:value={secondFactorKind}>
            <option value="none">None</option>
            <option value="totp">Authenticator code (TOTP)</option>
            <option value="recovery">One-time recovery code</option>
          </SelectInput>
        </FormField>

        {#if secondFactorKind !== "none"}
          <FormField
            for="secondFactorCode"
            label={secondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
            class="pt-1"
          >
            <TextInput
              id="secondFactorCode"
              name="secondFactorCode"
              type="text"
              required
              mono
              autocomplete={secondFactorKind === "totp" ? "one-time-code" : "off"}
              inputmode={secondFactorKind === "totp" ? "numeric" : "text"}
              placeholder={secondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
            />
          </FormField>
        {/if}
      </div>

      <Button type="submit" variant="primary" fullWidth disabled={pendingAuth !== "idle"}>
        {pendingAuth === "password" ? "Signing in..." : "Sign in"}
      </Button>
    </form>
  </SurfaceCard>

  {#if passkeyCard.visible}
    <SurfaceCard as="section" padding="sm">
      <div class="flex flex-wrap items-center justify-between gap-4">
        <div class="space-y-1">
          <SectionHeading title="Passkey" level="h2" />
          <p class="text-xs text-fg-secondary">{passkeyCard.description}</p>
        </div>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onclick={handlePasskeySignIn}
          disabled={passkeyCard.buttonDisabled}
          class="shrink-0"
        >
          {passkeyCard.buttonLabel}
        </Button>
      </div>
    </SurfaceCard>
  {/if}
</div>
