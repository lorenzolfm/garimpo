<script lang="ts">
  import SecondFactorFields from "$lib/components/SecondFactorFields.svelte";
  import Timestamp from "$lib/components/Timestamp.svelte";
  import { enhance } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import AlertBanner from "$lib/components/ui/AlertBanner.svelte";
  import Button from "$lib/components/ui/Button.svelte";
  import FormField from "$lib/components/ui/FormField.svelte";
  import SectionHeading from "$lib/components/ui/SectionHeading.svelte";
  import SelectInput from "$lib/components/ui/SelectInput.svelte";
  import SurfaceCard from "$lib/components/ui/SurfaceCard.svelte";
  import TextInput from "$lib/components/ui/TextInput.svelte";
  import {
    canDismissPasskeyRemove,
    resolvePasskeyRemoveState,
    type RemoveDisclosureOverride,
  } from "$lib/auth-ui";
  import { createGuardedEnhance } from "$lib/form-submit";
  import { shortId } from "$lib/format";
  import { assertInvariant } from "$lib/invariant";
  import type { WebAuthnSupport } from "$lib/step-up";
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

  const totpEnabled = $derived(data.totpEnabled);
  const hasPasskeys = $derived(data.passkeys.ok && data.passkeys.items.length > 0);

  let webauthnSupport = $state<WebAuthnSupport>("checking");
  let passkeyName = $state("");
  let stepUpChoice = $state<"password" | "passkey">("password");
  const stepUpKind = $derived.by((): "password" | "passkey" => {
    if (!hasPasskeys) {
      return "password";
    }
    return totpEnabled ? stepUpChoice : "passkey";
  });
  let addPassword = $state("");
  let addSecondFactorKind = $state<"totp" | "recovery">("totp");
  let addSecondFactorCode = $state("");
  let adding = $state(false);
  let addError = $state<string | null>(null);
  let addSuccess = $state<string | null>(null);

  let removeOverride = $state.raw<RemoveDisclosureOverride<ActionData> | null>(null);
  const passkeyIds = $derived(
    data.passkeys.ok
      ? new Set(data.passkeys.items.map((passkey) => passkey.credentialId))
      : new Set<string>(),
  );
  const removeState = $derived(resolvePasskeyRemoveState(form, removeOverride, passkeyIds));
  const activeRemoveId = $derived(removeState.activeRemoveId);
  const removeError = $derived(removeState.errorPlacement);
  let removeSecondFactorKind = $derived<"totp" | "recovery">(
    form?.removeSecondFactorKind === "recovery" ? "recovery" : "totp",
  );
  let removing = $state(false);
  let pendingRemoveFocus: { removedId: string; adjacentId: string | null } | null = null;
  let lastHandledRemovedForm: ActionData = null;

  function removeEnhance(credentialId: string) {
    assertInvariant(credentialId.length > 0, "credentialId must be non-empty");
    return createGuardedEnhance({
      isPending: () => removing,
      onStart: () => {
        const items = data.passkeys.ok ? data.passkeys.items : [];
        const index = items.findIndex((item) => item.credentialId === credentialId);
        const adjacentId =
          index === -1
            ? null
            : (items[index + 1]?.credentialId ?? items[index - 1]?.credentialId ?? null);
        pendingRemoveFocus = { removedId: credentialId, adjacentId };
        removing = true;
      },
      onFinish: () => {
        assertInvariant(removing, "removeEnhance must own removing state");
        removing = false;
        if (!form?.removed) {
          pendingRemoveFocus = null;
        }
      },
      updateOptions: { refreshAll: true },
    });
  }

  $effect(() => {
    const currentForm = form;
    if (!currentForm?.removed || removing) {
      return;
    }
    if (currentForm === lastHandledRemovedForm || pendingRemoveFocus === null) {
      return;
    }
    lastHandledRemovedForm = currentForm;
    const { adjacentId } = pendingRemoveFocus;
    pendingRemoveFocus = null;
    let cancelled = false;
    void tick().then(() => {
      if (
        cancelled ||
        form !== currentForm ||
        activeRemoveId !== null ||
        typeof document === "undefined"
      ) {
        return;
      }
      const remainingIds = data.passkeys.ok
        ? data.passkeys.items.map((item) => item.credentialId)
        : [];
      const nextId =
        adjacentId !== null && remainingIds.includes(adjacentId)
          ? adjacentId
          : (remainingIds[0] ?? null);
      const target =
        nextId !== null
          ? document.getElementById(`rm-trigger-${nextId}`)
          : document.getElementById("passkeyName");
      target?.focus();
    });
    return () => {
      cancelled = true;
    };
  });

  onMount(() => {
    webauthnSupport = isWebAuthnSupported() ? "supported" : "unsupported";
  });

  async function openRemovePanel(credentialId: string) {
    assertInvariant(credentialId.length > 0, "credentialId must be non-empty");
    if (removing) {
      return;
    }
    removeOverride = { forForm: form, state: "open", credentialId };
    await tick();
    if (activeRemoveId === credentialId && !removing && typeof document !== "undefined") {
      document.getElementById(`rm-pwd-${credentialId}`)?.focus();
    }
  }

  async function closeRemovePanel(credentialId: string) {
    assertInvariant(credentialId.length > 0, "credentialId must be non-empty");
    if (activeRemoveId !== credentialId || !canDismissPasskeyRemove(activeRemoveId, removing)) {
      return;
    }
    removeOverride = { forForm: form, state: "closed" };
    await tick();
    if (activeRemoveId === null && typeof document !== "undefined") {
      document.getElementById(`rm-trigger-${credentialId}`)?.focus();
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    const targetId = activeRemoveId;
    if (
      targetId === null ||
      !canDismissPasskeyRemove(targetId, removing) ||
      event.key !== "Escape" ||
      event.isComposing ||
      event.defaultPrevented
    ) {
      return;
    }
    const row = document.getElementById(`rm-row-${targetId}`);
    if (row?.contains(document.activeElement)) {
      event.preventDefault();
      void closeRemovePanel(targetId);
    }
  }

  async function handleAddPasskey(event: SubmitEvent) {
    event.preventDefault();
    if (adding) {
      return;
    }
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
    } catch (caught) {
      addError = caught instanceof Error ? caught.message : String(caught);
    } finally {
      try {
        await invalidateAll();
      } catch {
        if (addSuccess !== null) {
          addSuccess = `${addSuccess} Reload the page to see the updated list.`;
        }
      } finally {
        adding = false;
      }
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

    {#if removeError.kind === "banner"}
      <AlertBanner tone="error">{removeError.message}</AlertBanner>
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
            {@const inlineError =
              removeError.kind === "inline" && removeError.credentialId === passkey.credentialId
                ? removeError.message
                : null}
            <li id={`rm-row-${passkey.credentialId}`} class="space-y-3 p-5">
              <div class="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <p class="text-sm font-medium text-fg-primary">{passkey.name}</p>
                  <p class="mt-0.5 font-mono text-xs text-fg-muted">
                    ID: {shortId(passkey.credentialId)} &middot; added
                    <Timestamp iso={passkey.addedAt} />
                  </p>
                </div>
                <Button
                  id={`rm-trigger-${passkey.credentialId}`}
                  type="button"
                  variant={isRemoveOpen ? "secondary" : "danger"}
                  size="sm"
                  disabled={removing}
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
                  use:enhance={removeEnhance(passkey.credentialId)}
                  class="space-y-3 rounded-control border border-border-subtle bg-surface-header/70
                         p-4"
                >
                  <input type="hidden" name="credentialId" value={passkey.credentialId} />

                  {#if inlineError}
                    <AlertBanner tone="error">{inlineError}</AlertBanner>
                  {/if}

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

                  <SecondFactorFields
                    enabled={totpEnabled}
                    hiddenFallback
                    kindId={`rm-sf-kind-${passkey.credentialId}`}
                    codeId={`rm-sf-code-${passkey.credentialId}`}
                    kindName="secondFactorKind"
                    codeName="secondFactorCode"
                    layout="grid"
                    size="sm"
                    totpLabel="TOTP code"
                    bind:kind={removeSecondFactorKind}
                  />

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
        {#if !hasPasskeys}
          Requires fresh verification with your password{totpEnabled ? " and TOTP" : ""}.
        {:else if totpEnabled}
          Requires fresh verification with your password and TOTP or an existing passkey.
        {:else}
          Requires fresh verification with an existing passkey.
        {/if}
      </p>
    </div>

    {#if webauthnSupport === "checking"}
      <p class="text-sm text-fg-secondary">Checking browser passkey support...</p>
    {:else if webauthnSupport === "unsupported"}
      <p class="text-sm text-fg-secondary">
        WebAuthn passkeys are not supported in this browser context.
      </p>
    {:else if webauthnSupport === "supported"}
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

        {#if hasPasskeys && totpEnabled}
          <FormField for="stepUpKind" label="Confirm With">
            <SelectInput id="stepUpKind" bind:value={stepUpChoice}>
              <option value="password">Password and TOTP</option>
              <option value="passkey">Existing passkey</option>
            </SelectInput>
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

          <SecondFactorFields
            enabled={totpEnabled}
            kindId="addSecondFactorKind"
            codeId="addSecondFactorCode"
            layout="grid"
            bind:kind={addSecondFactorKind}
            bind:code={addSecondFactorCode}
          />
        {/if}

        <Button type="submit" variant="primary" disabled={adding}>
          {adding ? "Registering passkey..." : "Register passkey"}
        </Button>
      </form>
    {/if}
  </SurfaceCard>
</div>
