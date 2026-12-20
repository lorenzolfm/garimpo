<script module lang="ts">
  import type { PasskeyAssertionPayload } from "$lib/webauthn";

  export type StepUpMethod = "passkey" | "password";

  export type StepUpPayload =
    | {
        kind: "password";
        password: string;
        secondFactorKind: "none";
      }
    | {
        kind: "password";
        password: string;
        secondFactorKind: "totp" | "recovery";
        secondFactorCode: string;
      }
    | {
        kind: "passkey";
        assertion: PasskeyAssertionPayload;
      };

  export interface StepUpSummaryItem {
    label: string;
    value: string;
    mono?: boolean;
  }

  export class StepUpActionError extends Error {
    requiredPermission?: string;

    constructor(message: string, requiredPermission?: string) {
      super(message);
      this.name = "StepUpActionError";
      this.requiredPermission = requiredPermission;
    }
  }
</script>

<script lang="ts">
  import {
    AlertBanner,
    Button,
    SegmentedToggle,
    SelectInput,
    TextInput,
    type SegmentedToggleOption,
  } from "$lib/components/ui";
  import { trapDialogTabKey } from "$lib/focus-trap";
  import { permissionLabel } from "$lib/labels";
  import { shortRpcName } from "$lib/permissions";
  import { getStepUpAssertion, isWebAuthnSupported } from "$lib/webauthn";
  import { onMount } from "svelte";

  interface Props {
    open: boolean;
    title: string;
    description?: string;
    summaryItems?: StepUpSummaryItem[];
    confirmLabel: string;
    confirmTone?: "primary" | "danger";
    hasPasskeys?: boolean | null;
    totpEnabled?: boolean;
    initialMethod?: StepUpMethod;
    onConfirm: (stepUp: StepUpPayload) => Promise<void>;
    onClose: () => void;
  }

  let {
    open,
    title,
    description = "",
    summaryItems = [],
    confirmLabel,
    confirmTone = "primary",
    hasPasskeys = false,
    totpEnabled = false,
    initialMethod = "passkey",
    onConfirm,
    onClose,
  }: Props = $props();

  const uid = $props.id();
  const titleId = `${uid}-title`;
  const descriptionId = `${uid}-description`;
  const passwordId = `${uid}-password`;
  const secondFactorKindId = `${uid}-2fa-kind`;
  const secondFactorCodeId = `${uid}-2fa-code`;
  const stepUpGroupId = `${uid}-step-up-method`;

  let mounted = $state(false);
  let webauthnSupported = $state(false);
  let method = $state<StepUpMethod>("password");
  let password = $state("");
  let selectedSecondFactor = $state<"totp" | "recovery">("totp");
  let secondFactorCode = $state("");
  let submitting = $state(false);
  let errorMessage = $state<string | null>(null);
  let requiredPermission = $state<string | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);
  let wasOpen = false;
  let userSelectedMethod = false;
  let previouslyFocused: HTMLElement | null = null;

  const canUsePasskey = $derived(webauthnSupported && hasPasskeys === true);
  const passwordLabel = $derived(totpEnabled ? "Password + 2FA" : "Password");
  const secondFactorKind = $derived<"none" | "totp" | "recovery">(
    totpEnabled ? selectedSecondFactor : "none",
  );
  const stepUpOptions = $derived<readonly SegmentedToggleOption<StepUpMethod>[]>([
    { value: "passkey", label: "Passkey", disabled: !canUsePasskey },
    { value: "password", label: passwordLabel },
  ]);
  const passkeyUnavailableNote = $derived.by((): string | null => {
    if (canUsePasskey) {
      return null;
    }
    if (mounted && !webauthnSupported) {
      return `WebAuthn passkeys are not supported in this browser. Verify with ${passwordLabel}.`;
    }
    if (hasPasskeys === false) {
      return `No passkeys registered. Add one under Passkeys or verify with ${passwordLabel}.`;
    }
    if (hasPasskeys === null) {
      return `Passkey status unavailable. Verify with ${passwordLabel}.`;
    }
    return null;
  });

  function clearSecrets() {
    password = "";
    secondFactorCode = "";
  }

  onMount(() => {
    webauthnSupported = isWebAuthnSupported();
    mounted = true;
    if (
      open &&
      !userSelectedMethod &&
      initialMethod === "passkey" &&
      webauthnSupported &&
      hasPasskeys === true
    ) {
      method = "passkey";
    }
  });

  $effect(() => {
    if (open && !wasOpen) {
      clearSecrets();
      selectedSecondFactor = "totp";
      errorMessage = null;
      requiredPermission = null;
      submitting = false;
      userSelectedMethod = false;
      if (initialMethod === "passkey" && canUsePasskey) {
        method = "passkey";
      } else {
        method = "password";
      }
      if (typeof document !== "undefined") {
        previouslyFocused =
          document.activeElement instanceof HTMLElement ? document.activeElement : null;
        queueMicrotask(() => {
          dialogEl?.focus();
        });
      }
    } else if (!open && wasOpen) {
      clearSecrets();
      selectedSecondFactor = "totp";
      errorMessage = null;
      requiredPermission = null;
      userSelectedMethod = false;
      if (previouslyFocused && previouslyFocused.isConnected) {
        previouslyFocused.focus();
      }
      previouslyFocused = null;
    } else if (open && method === "passkey" && !canUsePasskey) {
      method = "password";
    }
    wasOpen = open;
  });

  function handleKeydown(event: KeyboardEvent) {
    if (!open) {
      return;
    }
    if (event.key === "Escape" && !submitting) {
      event.preventDefault();
      onClose();
      return;
    }
    trapDialogTabKey(event, dialogEl);
  }

  function handleMethodChange(nextMethod: StepUpMethod) {
    userSelectedMethod = true;
    if (nextMethod === "passkey") {
      clearSecrets();
    }
    errorMessage = null;
    requiredPermission = null;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (submitting) {
      return;
    }

    errorMessage = null;
    requiredPermission = null;

    if (method === "passkey" && !canUsePasskey) {
      errorMessage =
        passkeyUnavailableNote ??
        `Passkey verification is unavailable. Verify with ${passwordLabel} instead.`;
      return;
    }

    if (method === "password") {
      if (!password) {
        errorMessage = "Enter your current password to continue.";
        return;
      }
      if (secondFactorKind !== "none" && !secondFactorCode.trim()) {
        errorMessage =
          secondFactorKind === "totp"
            ? "Enter your 6-digit TOTP code to continue."
            : "Enter a recovery code to continue.";
        return;
      }
    }

    submitting = true;
    try {
      let stepUp: StepUpPayload;
      if (method === "passkey") {
        const assertion = await getStepUpAssertion();
        stepUp = { kind: "passkey", assertion };
      } else if (secondFactorKind === "none") {
        stepUp = {
          kind: "password",
          password,
          secondFactorKind: "none",
        };
      } else {
        stepUp = {
          kind: "password",
          password,
          secondFactorKind,
          secondFactorCode: secondFactorCode.trim(),
        };
      }

      await onConfirm(stepUp);
      clearSecrets();
      if (open) {
        onClose();
      }
    } catch (caught) {
      if (caught instanceof StepUpActionError) {
        errorMessage = caught.message;
        requiredPermission = caught.requiredPermission ?? null;
      } else {
        errorMessage = caught instanceof Error ? caught.message : String(caught);
      }
    } finally {
      submitting = false;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-surface-overlay p-4
           backdrop-blur-xs"
    role="presentation"
    onclick={(event) => {
      if (event.target === event.currentTarget && !submitting) {
        onClose();
      }
    }}
  >
    <div
      bind:this={dialogEl}
      tabindex="-1"
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      aria-describedby={description ? descriptionId : undefined}
      class="surface-card w-full max-w-md rounded-card border border-border-default p-6 shadow-2xl"
    >
      <div class="flex items-start justify-between gap-4 border-b border-border-subtle pb-4">
        <div>
          <h2 id={titleId} class="text-base font-semibold text-fg-primary">
            {title}
          </h2>
          {#if description}
            <p id={descriptionId} class="mt-1 text-xs text-fg-secondary">{description}</p>
          {/if}
        </div>
        <Button variant="secondary" size="sm" disabled={submitting} onclick={onClose}>Close</Button>
      </div>

      {#if summaryItems.length > 0}
        <dl
          class="mt-4 space-y-2 rounded-control border border-border-subtle bg-canvas px-3.5 py-3
                 text-xs"
        >
          {#each summaryItems as item, index (`${index}:${item.label}`)}
            <div class="flex flex-wrap items-baseline justify-between gap-2">
              <dt class="font-mono uppercase tracking-wider text-fg-muted">{item.label}</dt>
              <dd
                class={item.mono
                  ? "break-all font-mono text-fg-primary"
                  : "font-medium text-fg-primary"}
              >
                {item.value}
              </dd>
            </div>
          {/each}
        </dl>
      {/if}

      {#if errorMessage}
        <AlertBanner tone="error" class="mt-4 px-3.5 py-2.5 text-xs">
          <p>{errorMessage}</p>
          {#if requiredPermission}
            <p class="mt-1.5">
              Missing permission:
              <span class="font-medium text-fg-primary">{permissionLabel(requiredPermission)}</span>
              (<code
                class="rounded-control border border-status-error-border bg-canvas px-1.5 py-0.5
                       font-mono text-[11px]"
              >
                {shortRpcName(requiredPermission)}
              </code>)
            </p>
          {/if}
        </AlertBanner>
      {/if}

      <form class="mt-4 space-y-4" onsubmit={handleSubmit}>
        <div class="space-y-2">
          <SegmentedToggle
            id={stepUpGroupId}
            label="Step-Up Verification"
            options={stepUpOptions}
            bind:value={method}
            disabled={submitting}
            tone="neutral"
            onchange={handleMethodChange}
          />
          {#if passkeyUnavailableNote}
            <p class="text-xs text-status-warning-text">{passkeyUnavailableNote}</p>
          {/if}
        </div>

        {#if method === "passkey"}
          <p class="text-xs text-fg-secondary">
            Your browser will prompt you to verify with a registered passkey or security key.
          </p>
        {:else}
          <div class="space-y-3">
            <TextInput
              id={passwordId}
              label="Current Password"
              type="password"
              autocomplete="current-password"
              required
              disabled={submitting}
              bind:value={password}
            />

            {#if totpEnabled}
              <SelectInput
                id={secondFactorKindId}
                label="Second Factor"
                disabled={submitting}
                bind:value={selectedSecondFactor}
                onchange={() => {
                  secondFactorCode = "";
                }}
              >
                <option value="totp">TOTP code</option>
                <option value="recovery">Recovery code</option>
              </SelectInput>

              <TextInput
                id={secondFactorCodeId}
                label={selectedSecondFactor === "totp" ? "6-Digit TOTP Code" : "Recovery Code"}
                type="text"
                mono
                inputmode={selectedSecondFactor === "totp" ? "numeric" : "text"}
                autocomplete={selectedSecondFactor === "totp" ? "one-time-code" : "off"}
                required
                disabled={submitting}
                bind:value={secondFactorCode}
                placeholder={selectedSecondFactor === "totp" ? "123456" : "Enter recovery code"}
              />
            {/if}
          </div>
        {/if}

        <div class="flex items-center justify-end gap-2.5 border-t border-border-subtle pt-4">
          <Button variant="secondary" size="sm" disabled={submitting} onclick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant={confirmTone === "danger" ? "danger" : "primary"}
            size="sm"
            disabled={submitting || (method === "passkey" && !canUsePasskey)}
          >
            {#if submitting}
              Verifying...
            {:else}
              {confirmLabel}
            {/if}
          </Button>
        </div>
      </form>
    </div>
  </div>
{/if}
