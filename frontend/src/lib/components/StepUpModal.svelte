<script module lang="ts">
  import type { PasskeyAssertionPayload } from "$lib/webauthn";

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

  export type StepUpSummaryItem = { label: string; mono?: boolean } & (
    { value: string; timestamp?: never } | { value?: string; timestamp: string }
  );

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
  import Timestamp from "$lib/components/Timestamp.svelte";
  import StepUpMethodToggle from "$lib/components/StepUpMethodToggle.svelte";
  import { AlertBanner, Button, SelectInput, TextInput } from "$lib/components/ui";
  import { trapDialogTabKey } from "$lib/focus-trap";
  import { assertInvariant } from "$lib/invariant";
  import { permissionLabel } from "$lib/labels";
  import { shortRpcName } from "$lib/permissions";
  import {
    isMethodEnabled,
    resolveStepUp,
    type PasskeyEnrollment,
    type StepUpMethod,
    type WebAuthnSupport,
  } from "$lib/step-up";
  import { getStepUpAssertion, isWebAuthnSupported } from "$lib/webauthn";
  import { onMount } from "svelte";

  interface Props {
    open: boolean;
    title: string;
    description?: string;
    summaryItems?: StepUpSummaryItem[];
    confirmLabel: string;
    confirmTone?: "primary" | "danger";
    passkeyEnrollment: PasskeyEnrollment;
    totpEnabled: boolean;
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
    passkeyEnrollment,
    totpEnabled,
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

  interface StepUpModalError {
    readonly message: string;
    readonly requiredPermission: string | null;
    readonly sequence: number;
  }

  let webauthnSupport = $state<WebAuthnSupport>("checking");
  let chosenMethod = $state<StepUpMethod | null>(null);
  let password = $state("");
  let selectedSecondFactor = $state<"totp" | "recovery">("totp");
  let secondFactorCode = $state("");
  let submitting = $state(false);
  let submitError = $state<StepUpModalError | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);
  let errorBannerEl = $state<HTMLDivElement | null>(null);
  let wasOpen = false;
  let previouslyFocused: HTMLElement | null = null;
  let errorSequence = 0;

  const resolution = $derived(
    resolveStepUp(webauthnSupport, passkeyEnrollment, totpEnabled, chosenMethod ?? initialMethod),
  );
  const secondFactorKind = $derived<"none" | "totp" | "recovery">(
    totpEnabled ? selectedSecondFactor : "none",
  );

  function clearSecrets() {
    password = "";
    secondFactorCode = "";
  }

  function reportSubmitError(message: string, permission: string | null = null) {
    const trimmed = message.trim();
    assertInvariant(trimmed.length > 0, "step-up error message must be non-empty");
    const normalizedPermission = permission?.trim() || null;
    errorSequence += 1;
    assertInvariant(errorSequence > 0, "step-up error sequence must stay positive");
    submitError = {
      message: trimmed,
      requiredPermission: normalizedPermission,
      sequence: errorSequence,
    };
  }

  onMount(() => {
    webauthnSupport = isWebAuthnSupported() ? "supported" : "unsupported";
  });

  $effect(() => {
    if (open && !wasOpen) {
      clearSecrets();
      selectedSecondFactor = "totp";
      submitError = null;
      submitting = false;
      chosenMethod = null;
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
      submitError = null;
      chosenMethod = null;
      if (previouslyFocused && previouslyFocused.isConnected) {
        previouslyFocused.focus();
      }
      previouslyFocused = null;
    }
    wasOpen = open;
  });

  $effect(() => {
    if (open && submitError !== null) {
      void submitError.sequence;
      errorBannerEl?.scrollIntoView?.({ block: "nearest" });
    }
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
    if (!isMethodEnabled(resolution, nextMethod)) {
      return;
    }
    chosenMethod = nextMethod;
    if (nextMethod === "passkey") {
      clearSecrets();
    }
    submitError = null;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (submitting) {
      return;
    }
    const active = resolution;
    if (active.kind !== "ready") {
      return;
    }

    submitError = null;

    const activeSecondFactor = secondFactorKind;
    if (active.method === "password") {
      if (!active.passwordEnabled) {
        throw new Error("Invariant violation: password step-up submitted while disabled");
      }
      if (!password) {
        reportSubmitError("Enter your current password to continue.");
        return;
      }
      if (activeSecondFactor !== "none" && !secondFactorCode.trim()) {
        reportSubmitError(
          activeSecondFactor === "totp"
            ? "Enter your 6-digit TOTP code to continue."
            : "Enter a recovery code to continue.",
        );
        return;
      }
    } else if (!active.passkeyEnabled) {
      throw new Error("Invariant violation: passkey step-up submitted while disabled");
    }

    submitting = true;
    try {
      let stepUp: StepUpPayload;
      if (active.method === "passkey") {
        const assertion = await getStepUpAssertion();
        stepUp = { kind: "passkey", assertion };
      } else if (activeSecondFactor === "none") {
        if (totpEnabled || passkeyEnrollment === "registered") {
          throw new Error("Invariant violation: password-only proof built when forbidden");
        }
        stepUp = {
          kind: "password",
          password,
          secondFactorKind: "none",
        };
      } else {
        stepUp = {
          kind: "password",
          password,
          secondFactorKind: activeSecondFactor,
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
        reportSubmitError(
          caught.message.trim() || "Step-up verification failed.",
          caught.requiredPermission ?? null,
        );
      } else {
        const rawMessage = caught instanceof Error ? caught.message : String(caught);
        reportSubmitError(rawMessage.trim() || "Step-up verification failed.");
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
      class="surface-card flex max-h-[calc(100dvh-2rem)] w-full max-w-md flex-col overflow-hidden
             rounded-card border border-border-default shadow-2xl"
    >
      <div
        class="flex shrink-0 items-start justify-between gap-4 border-b border-border-subtle px-6
               pt-5 pb-4"
      >
        <div class="min-w-0">
          <h2 id={titleId} class="text-base font-semibold text-fg-primary">
            {title}
          </h2>
          {#if description}
            <p id={descriptionId} class="mt-1 text-xs text-fg-secondary">{description}</p>
          {/if}
        </div>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          class="shrink-0"
          disabled={submitting}
          onclick={onClose}
        >
          Close
        </Button>
      </div>

      <form class="flex min-h-0 flex-1 flex-col" onsubmit={handleSubmit}>
        <div class="min-h-0 flex-1 space-y-4 overflow-y-auto px-6 py-4">
          {#if summaryItems.length > 0}
            <dl
              class="space-y-2 rounded-control border border-border-subtle bg-canvas px-3.5 py-3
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
                    {#if item.timestamp !== undefined}
                      {#if item.value}{item.value}{" · "}{/if}<Timestamp iso={item.timestamp} />
                    {:else}
                      {item.value}
                    {/if}
                  </dd>
                </div>
              {/each}
            </dl>
          {/if}

          {#if submitError}
            <div bind:this={errorBannerEl}>
              <AlertBanner tone="error" class="px-3.5 py-2.5 text-xs">
                <p>{submitError.message}</p>
                {#if submitError.requiredPermission}
                  <p class="mt-1.5">
                    Missing permission:
                    <span class="font-medium text-fg-primary">
                      {permissionLabel(submitError.requiredPermission)}
                    </span>
                    (<code
                      class="rounded-control border border-status-error-border bg-canvas px-1.5
                             py-0.5 font-mono text-[11px]"
                    >
                      {shortRpcName(submitError.requiredPermission)}
                    </code>)
                  </p>
                {/if}
              </AlertBanner>
            </div>
          {/if}

          <StepUpMethodToggle
            id={stepUpGroupId}
            {resolution}
            disabled={submitting}
            onchange={handleMethodChange}
          />

          {#if resolution.kind === "checking"}
            <p class="text-xs text-fg-secondary">Checking browser passkey support...</p>
          {:else if resolution.kind === "blocked"}
            <p class="text-xs text-fg-secondary">
              No step-up verification method is available in this browser.
            </p>
          {:else if resolution.method === "passkey"}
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
        </div>

        <div
          class="flex shrink-0 items-center justify-end gap-2.5 border-t border-border-subtle
                 bg-surface-subtle/60 px-6 py-4"
        >
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={submitting}
            onclick={onClose}
          >
            Cancel
          </Button>
          <Button
            type="submit"
            variant={confirmTone === "danger" ? "danger" : "primary"}
            size="sm"
            disabled={submitting || resolution.kind !== "ready"}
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
