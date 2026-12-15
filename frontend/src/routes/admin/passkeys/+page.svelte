<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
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
  import { formatTimestamp, shortId } from "$lib/format";
  import {
    createPasskeyCredential,
    getPasskeyAssertion,
    isWebAuthnSupported,
    readJsonResponse,
    type PasskeyAssertOptions,
    type PasskeyCreateOptions,
  } from "$lib/webauthn";
  import { onMount } from "svelte";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  let webauthnSupported = $state(false);
  let passkeyName = $state("");
  let stepUpKind = $state<"password" | "passkey">("password");
  let addPassword = $state("");
  let addSecondFactorKind = $state<"none" | "totp" | "recovery">("none");
  let addSecondFactorCode = $state("");
  let adding = $state(false);
  let addError = $state<string | null>(null);
  let addSuccess = $state<string | null>(null);

  type RemoveDisclosureOverride =
    | { readonly forForm: ActionData; readonly state: "closed" }
    | { readonly forForm: ActionData; readonly state: "open"; readonly credentialId: string };

  let removeOverride = $state.raw<RemoveDisclosureOverride | null>(null);
  const activeRemoveId = $derived.by((): string | null => {
    if (removeOverride !== null && removeOverride.forForm === form) {
      return removeOverride.state === "open" ? removeOverride.credentialId : null;
    }
    if (form?.removed) {
      return null;
    }
    const serverCredentialId = form?.removeCredentialId;
    return serverCredentialId ? serverCredentialId : null;
  });
  let removeSecondFactorKind = $state<"none" | "totp" | "recovery">("none");
  let removing = $state(false);

  $effect(() => {
    if (!data.passkeys.ok || data.passkeys.items.length === 0) {
      stepUpKind = "password";
    }
  });

  $effect(() => {
    if (form?.removeSecondFactorKind) {
      removeSecondFactorKind = form.removeSecondFactorKind;
    }
  });

  onMount(() => {
    webauthnSupported = isWebAuthnSupported();
  });

  async function handleAddPasskey(event: SubmitEvent) {
    event.preventDefault();
    addError = null;
    addSuccess = null;

    const trimmedName = passkeyName.trim();
    if (!trimmedName) {
      addError = "Enter a name for this passkey.";
      return;
    }
    if (stepUpKind === "password" && !addPassword) {
      addError = "Enter your current password to confirm adding a passkey.";
      return;
    }
    if (
      stepUpKind === "password" &&
      addSecondFactorKind !== "none" &&
      !addSecondFactorCode.trim()
    ) {
      addError = "Enter your second factor code, or select None.";
      return;
    }

    adding = true;
    try {
      const beginRes = await fetch("/admin/passkeys/begin", {
        method: "POST",
        headers: { accept: "application/json" },
      });
      const beginData = await readJsonResponse<PasskeyCreateOptions>(
        beginRes,
        "Could not start passkey registration.",
      );

      const registration = await createPasskeyCredential(beginData);

      let stepUp: Record<string, unknown>;
      if (stepUpKind === "passkey") {
        const stepRes = await fetch("/admin/passkeys/step-up", {
          method: "POST",
          headers: { accept: "application/json" },
        });
        const stepData = await readJsonResponse<PasskeyAssertOptions>(
          stepRes,
          "Could not start passkey verification.",
        );
        const assertion = await getPasskeyAssertion(stepData);
        stepUp = { kind: "passkey", assertion };
      } else {
        stepUp = {
          kind: "password",
          password: addPassword,
          secondFactorKind: addSecondFactorKind,
          secondFactorCode: addSecondFactorCode.trim(),
        };
      }

      const finishRes = await fetch("/admin/passkeys/finish", {
        method: "POST",
        headers: {
          "content-type": "application/json",
          accept: "application/json",
        },
        body: JSON.stringify({ name: trimmedName, registration, stepUp }),
      });
      await readJsonResponse<{ ok?: boolean }>(finishRes, "Failed to register passkey.");

      passkeyName = "";
      addPassword = "";
      addSecondFactorCode = "";
      addSuccess = `Passkey "${trimmedName}" registered.`;
      await invalidateAll();
    } catch (caught) {
      addError = caught instanceof Error ? caught.message : String(caught);
    } finally {
      adding = false;
    }
  }
</script>

<div class="mx-auto max-w-3xl space-y-6">
  <PageHeader title="Passkeys">
    Register WebAuthn passkeys for passwordless sign-in and step-up verification.
    {#snippet status()}
      <AdminSubNav current="/admin/passkeys" />
    {/snippet}
  </PageHeader>

  <section class="space-y-4">
    <SectionHeading title="Registered Passkeys" />

    {#if form?.removed}
      <AlertBanner tone="success">Passkey removed.</AlertBanner>
    {/if}

    {#if form?.removeError}
      <AlertBanner tone="error">{form.removeError}</AlertBanner>
    {/if}

    {#if !data.passkeys.ok}
      <AlertBanner tone="error">{data.passkeys.message}</AlertBanner>
    {:else if data.passkeys.items.length === 0}
      <SurfaceCard padding="sm">
        <p class="text-sm text-fg-secondary">No passkeys registered yet.</p>
      </SurfaceCard>
    {:else}
      <SurfaceCard as="div" padding="none" class="overflow-hidden">
        <ul class="divide-y divide-border-subtle">
          {#each data.passkeys.items as passkey (passkey.credentialId)}
            {@const isRemoveOpen = activeRemoveId === passkey.credentialId}
            {@const removeFormId = `rm-form-${passkey.credentialId}`}
            <li class="space-y-3 p-5">
              <div class="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <p class="text-sm font-medium text-fg-primary">{passkey.name}</p>
                  <p class="mt-0.5 font-mono text-xs text-fg-muted">
                    ID: {shortId(passkey.credentialId)} &middot; added
                    {formatTimestamp(passkey.addedAt)}
                  </p>
                </div>
                <Button
                  type="button"
                  variant={isRemoveOpen ? "secondary" : "destructive"}
                  size="sm"
                  aria-expanded={isRemoveOpen}
                  aria-controls={removeFormId}
                  aria-label={isRemoveOpen
                    ? `Cancel removing passkey ${passkey.name}`
                    : `Remove passkey ${passkey.name}`}
                  onclick={() => {
                    removeOverride = isRemoveOpen
                      ? { forForm: form, state: "closed" }
                      : { forForm: form, state: "open", credentialId: passkey.credentialId };
                  }}
                >
                  {isRemoveOpen ? "Cancel" : "Remove"}
                </Button>
              </div>

              {#if isRemoveOpen}
                <form
                  id={removeFormId}
                  method="POST"
                  action="?/remove"
                  use:enhance={() => {
                    removing = true;
                    return async ({ update }) => {
                      removing = false;
                      removeOverride = null;
                      await update();
                    };
                  }}
                  class="space-y-3 rounded-control border border-border-subtle
                         bg-surface-elevated/60 p-4"
                >
                  <input type="hidden" name="credentialId" value={passkey.credentialId} />

                  <TextInput
                    id={`rm-pwd-${passkey.credentialId}`}
                    name="password"
                    type="password"
                    label="Current Password"
                    required
                    size="sm"
                    autocomplete="current-password"
                  />

                  <div class="grid gap-3 sm:grid-cols-2">
                    <SelectInput
                      id={`rm-sf-kind-${passkey.credentialId}`}
                      name="secondFactorKind"
                      label="Second Factor"
                      size="sm"
                      bind:value={removeSecondFactorKind}
                    >
                      <option value="none">None</option>
                      <option value="totp">Authenticator code (TOTP)</option>
                      <option value="recovery">One-time recovery code</option>
                    </SelectInput>

                    {#if removeSecondFactorKind !== "none"}
                      <TextInput
                        id={`rm-sf-code-${passkey.credentialId}`}
                        name="secondFactorCode"
                        type="text"
                        label={removeSecondFactorKind === "totp" ? "TOTP code" : "Recovery code"}
                        required
                        size="sm"
                        mono
                      />
                    {/if}
                  </div>

                  <Button type="submit" variant="destructive" size="sm" disabled={removing}>
                    {removing ? "Removing..." : "Confirm removal"}
                  </Button>
                </form>
              {/if}
            </li>
          {/each}
        </ul>
      </SurfaceCard>
    {/if}
  </section>

  <SurfaceCard as="section" class="space-y-4">
    <div>
      <SectionHeading title="Add Passkey" />
      <p class="mt-1 text-xs text-fg-secondary">
        Requires fresh verification with your password (and TOTP if enabled) or an existing passkey.
      </p>
    </div>

    {#if !webauthnSupported}
      <p class="text-sm text-fg-secondary">
        WebAuthn passkeys are not supported in this browser context.
      </p>
    {:else}
      {#if addError}
        <AlertBanner tone="error">{addError}</AlertBanner>
      {/if}

      {#if addSuccess}
        <AlertBanner tone="success">{addSuccess}</AlertBanner>
      {/if}

      <form onsubmit={handleAddPasskey} class="space-y-4">
        <TextInput
          id="passkeyName"
          type="text"
          label="Passkey Name"
          required
          maxlength={64}
          bind:value={passkeyName}
          placeholder="YubiKey 5C / Laptop"
        />

        {#if data.passkeys.ok && data.passkeys.items.length > 0}
          <SelectInput id="stepUpKind" label="Confirm With" bind:value={stepUpKind}>
            <option value="password">Password (and TOTP if enabled)</option>
            <option value="passkey">Existing passkey</option>
          </SelectInput>
        {/if}

        {#if stepUpKind === "password"}
          <TextInput
            id="addPassword"
            type="password"
            label="Current Password"
            required
            autocomplete="current-password"
            bind:value={addPassword}
          />

          <div class="grid gap-4 sm:grid-cols-2">
            <SelectInput
              id="addSecondFactorKind"
              label="Second Factor"
              bind:value={addSecondFactorKind}
            >
              <option value="none">None</option>
              <option value="totp">Authenticator code (TOTP)</option>
              <option value="recovery">One-time recovery code</option>
            </SelectInput>

            {#if addSecondFactorKind !== "none"}
              <TextInput
                id="addSecondFactorCode"
                type="text"
                label={addSecondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
                required
                mono
                bind:value={addSecondFactorCode}
                placeholder={addSecondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
              />
            {/if}
          </div>
        {/if}

        <Button type="submit" variant="primary" disabled={adding}>
          {adding ? "Registering passkey..." : "Register passkey"}
        </Button>
      </form>
    {/if}
  </SurfaceCard>
</div>
