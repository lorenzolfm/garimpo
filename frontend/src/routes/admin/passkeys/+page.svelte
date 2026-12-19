<script lang="ts">
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import {
    AlertBanner,
    Button,
    FormField,
    HiddenInput,
    SectionHeading,
    Select,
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
  import { onMount, tick } from "svelte";
  import type { ActionData, PageData } from "./$types";

  let { data, form }: { data: PageData; form: ActionData } = $props();

  const totpEnabled = $derived(
    Boolean(data.totpEnabled ?? (data.admin?.status === "authenticated" && data.admin.totpEnabled)),
  );

  let webauthnSupported = $state(false);
  let passkeyName = $state("");
  let stepUpKind = $state<"password" | "passkey">("password");
  let addPassword = $state("");
  let addSecondFactorKind = $state<"totp" | "recovery">("totp");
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
  let removeSecondFactorKind = $derived<"totp" | "recovery">(
    form?.removeSecondFactorKind === "recovery" ? "recovery" : "totp",
  );
  let removing = $state(false);

  $effect(() => {
    if (!data.passkeys.ok || data.passkeys.items.length === 0) {
      stepUpKind = "password";
    }
  });

  onMount(() => {
    webauthnSupported = isWebAuthnSupported();
  });

  async function openRemovePanel(credentialId: string) {
    removeOverride = { forForm: form, state: "open", credentialId };
    await tick();
    if (typeof document === "undefined" || activeRemoveId !== credentialId) {
      return;
    }
    const input = document.getElementById(`rm-pwd-${credentialId}`);
    if (input instanceof HTMLElement && input.isConnected) {
      input.focus();
    }
  }

  async function closeRemovePanel(credentialId: string) {
    removeOverride = { forForm: form, state: "closed" };
    await tick();
    if (typeof document === "undefined") {
      return;
    }
    const trigger = document.getElementById(`rm-trigger-${credentialId}`);
    if (trigger instanceof HTMLElement && trigger.isConnected) {
      trigger.focus();
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      activeRemoveId === null ||
      event.key !== "Escape" ||
      event.isComposing ||
      event.defaultPrevented ||
      typeof document === "undefined"
    ) {
      return;
    }
    const row = document.getElementById(`rm-row-${activeRemoveId}`);
    if (row && document.activeElement instanceof Node && row.contains(document.activeElement)) {
      event.preventDefault();
      event.stopPropagation();
      void closeRemovePanel(activeRemoveId);
    }
  }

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
    if (stepUpKind === "password" && totpEnabled && !addSecondFactorCode.trim()) {
      addError =
        addSecondFactorKind === "totp" ? "Enter your 6-digit TOTP code." : "Enter a recovery code.";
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
          secondFactorKind: totpEnabled ? addSecondFactorKind : "none",
          secondFactorCode: totpEnabled ? addSecondFactorCode.trim() : "",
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

<svelte:window onkeydown={handleWindowKeydown} />

<div class="mx-auto max-w-2xl space-y-6">
  <section class="space-y-4">
    <SectionHeading title="Registered Passkeys" level="h2" />

    {#if form?.removed}
      <AlertBanner tone="ok">Passkey removed.</AlertBanner>
    {/if}

    {#if form?.removeError}
      <AlertBanner tone="error">{form.removeError}</AlertBanner>
    {/if}

    {#if !data.passkeys.ok}
      <AlertBanner tone="error">{data.passkeys.message}</AlertBanner>
    {:else if data.passkeys.items.length === 0}
      <SurfaceCard as="div" padding="sm">
        <p class="text-sm text-fg-secondary">No passkeys registered yet.</p>
      </SurfaceCard>
    {:else}
      <SurfaceCard as="div" padding="none" class="wrap-anywhere">
        <ul class="divide-y divide-border-subtle">
          {#each data.passkeys.items as passkey (passkey.credentialId)}
            {@const isRemoveOpen = activeRemoveId === passkey.credentialId}
            {@const removeFormId = `rm-form-${passkey.credentialId}`}
            <li id={`rm-row-${passkey.credentialId}`} class="space-y-3 p-5">
              <div class="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <p class="text-sm font-medium text-fg-primary">{passkey.name}</p>
                  <p class="mt-0.5 font-mono text-xs text-fg-muted">
                    ID: {shortId(passkey.credentialId)} &middot; added
                    {formatTimestamp(passkey.addedAt)}
                  </p>
                </div>
                <Button
                  id={`rm-trigger-${passkey.credentialId}`}
                  type="button"
                  variant={isRemoveOpen ? "secondary" : "danger"}
                  size="sm"
                  aria-expanded={isRemoveOpen}
                  aria-controls={removeFormId}
                  aria-label={isRemoveOpen
                    ? `Cancel removing passkey ${passkey.name}`
                    : `Remove passkey ${passkey.name}`}
                  onclick={() => {
                    if (isRemoveOpen) {
                      void closeRemovePanel(passkey.credentialId);
                    } else {
                      void openRemovePanel(passkey.credentialId);
                    }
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
                  class="space-y-3 rounded-control border border-border-subtle bg-surface-header/70
                         p-4"
                >
                  <input type="hidden" name="credentialId" value={passkey.credentialId} />

                  <FormField
                    for={`rm-pwd-${passkey.credentialId}`}
                    label="Current Password"
                    density="sm"
                  >
                    <TextInput
                      id={`rm-pwd-${passkey.credentialId}`}
                      name="password"
                      type="password"
                      required
                      size="sm"
                      autocomplete="current-password"
                    />
                  </FormField>

                  {#if totpEnabled}
                    <div class="grid gap-3 sm:grid-cols-2">
                      <FormField
                        for={`rm-sf-kind-${passkey.credentialId}`}
                        label="Second Factor"
                        density="sm"
                      >
                        <Select
                          id={`rm-sf-kind-${passkey.credentialId}`}
                          name="secondFactorKind"
                          size="sm"
                          bind:value={removeSecondFactorKind}
                        >
                          <option value="totp">Authenticator code (TOTP)</option>
                          <option value="recovery">One-time recovery code</option>
                        </Select>
                      </FormField>

                      <FormField
                        for={`rm-sf-code-${passkey.credentialId}`}
                        label={removeSecondFactorKind === "totp" ? "TOTP code" : "Recovery code"}
                        density="sm"
                      >
                        <TextInput
                          id={`rm-sf-code-${passkey.credentialId}`}
                          name="secondFactorCode"
                          type="text"
                          required
                          size="sm"
                          mono
                          autocomplete={removeSecondFactorKind === "totp" ? "one-time-code" : "off"}
                          inputmode={removeSecondFactorKind === "totp" ? "numeric" : "text"}
                          placeholder={removeSecondFactorKind === "totp"
                            ? "123456"
                            : "XXXX-XXXX-XXXX-XXXX"}
                        />
                      </FormField>
                    </div>
                  {:else}
                    <HiddenInput name="secondFactorKind" value="none" />
                  {/if}

                  <Button type="submit" variant="danger" size="sm" disabled={removing}>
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

  <SurfaceCard as="section" padding="md" class="space-y-4">
    <div class="space-y-1">
      <SectionHeading title="Add Passkey" level="h2" />
      <p class="text-xs text-fg-secondary">
        {#if totpEnabled}
          Requires fresh verification with your password and TOTP or an existing passkey.
        {:else}
          Requires fresh verification with your password or an existing passkey.
        {/if}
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
        <AlertBanner tone="ok">{addSuccess}</AlertBanner>
      {/if}

      <form onsubmit={handleAddPasskey} class="space-y-4">
        <FormField for="passkeyName" label="Passkey Name">
          <TextInput
            id="passkeyName"
            type="text"
            required
            maxlength={64}
            bind:value={passkeyName}
            placeholder="YubiKey 5C / Laptop"
          />
        </FormField>

        {#if data.passkeys.ok && data.passkeys.items.length > 0}
          <FormField for="stepUpKind" label="Confirm With">
            <Select id="stepUpKind" bind:value={stepUpKind}>
              <option value="password">{totpEnabled ? "Password (and TOTP)" : "Password"}</option>
              <option value="passkey">Existing passkey</option>
            </Select>
          </FormField>
        {/if}

        {#if stepUpKind === "password"}
          <FormField for="addPassword" label="Current Password">
            <TextInput
              id="addPassword"
              type="password"
              required
              autocomplete="current-password"
              bind:value={addPassword}
            />
          </FormField>

          {#if totpEnabled}
            <div class="grid gap-4 sm:grid-cols-2">
              <FormField for="addSecondFactorKind" label="Second Factor">
                <Select id="addSecondFactorKind" bind:value={addSecondFactorKind}>
                  <option value="totp">Authenticator code (TOTP)</option>
                  <option value="recovery">One-time recovery code</option>
                </Select>
              </FormField>

              <FormField
                for="addSecondFactorCode"
                label={addSecondFactorKind === "totp" ? "6-digit TOTP code" : "Recovery code"}
              >
                <TextInput
                  id="addSecondFactorCode"
                  type="text"
                  required
                  mono
                  autocomplete={addSecondFactorKind === "totp" ? "one-time-code" : "off"}
                  inputmode={addSecondFactorKind === "totp" ? "numeric" : "text"}
                  bind:value={addSecondFactorCode}
                  placeholder={addSecondFactorKind === "totp" ? "123456" : "XXXX-XXXX-XXXX-XXXX"}
                />
              </FormField>
            </div>
          {/if}
        {/if}

        <Button type="submit" variant="primary" disabled={adding}>
          {adding ? "Registering passkey..." : "Register passkey"}
        </Button>
      </form>
    {/if}
  </SurfaceCard>
</div>
