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
    getPasskeyAssertion,
    isWebAuthnSupported,
    readJsonResponse,
    type PasskeyAssertOptions,
  } from "$lib/webauthn";
  import { onMount } from "svelte";

  interface Props {
    open: boolean;
    title: string;
    description?: string;
    summaryItems?: StepUpSummaryItem[];
    confirmLabel: string;
    confirmTone?: "primary" | "danger";
    hasPasskeys?: boolean | null;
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
    hasPasskeys = true,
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

  let webauthnSupported = $state(false);
  let method = $state<StepUpMethod>("password");
  let password = $state("");
  let secondFactorKind = $state<"none" | "totp" | "recovery">("none");
  let secondFactorCode = $state("");
  let submitting = $state(false);
  let errorMessage = $state<string | null>(null);
  let requiredPermission = $state<string | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);
  let wasOpen = false;
  let userSelectedMethod = false;
  let previouslyFocused: HTMLElement | null = null;

  const canUsePasskey = $derived(webauthnSupported && hasPasskeys !== false);

  function clearSecrets() {
    password = "";
    secondFactorCode = "";
  }

  onMount(() => {
    webauthnSupported = isWebAuthnSupported();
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
      secondFactorKind = "none";
      errorMessage = null;
      requiredPermission = null;
      submitting = false;
      userSelectedMethod = false;
      if (initialMethod === "passkey" && webauthnSupported && hasPasskeys === true) {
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
      secondFactorKind = "none";
      errorMessage = null;
      requiredPermission = null;
      userSelectedMethod = false;
      if (previouslyFocused && previouslyFocused.isConnected) {
        previouslyFocused.focus();
      }
      previouslyFocused = null;
    }
    wasOpen = open;
  });

  function handleKeydown(event: KeyboardEvent) {
    if (open && event.key === "Escape" && !submitting) {
      event.preventDefault();
      onClose();
    }
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (submitting) {
      return;
    }

    errorMessage = null;
    requiredPermission = null;

    if (method === "passkey" && !canUsePasskey) {
      errorMessage = !webauthnSupported
        ? "WebAuthn passkeys are not supported in this browser."
        : "No passkeys are registered on your account. Verify with Password + 2FA instead.";
      return;
    }

    if (method === "password") {
      if (!password) {
        errorMessage = "Enter your current password to continue.";
        return;
      }
      if (secondFactorKind !== "none" && !secondFactorCode.trim()) {
        errorMessage = "Enter your second factor code, or select None.";
        return;
      }
    }

    submitting = true;
    try {
      let stepUp: StepUpPayload;
      if (method === "passkey") {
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
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-xs"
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
      class="w-full max-w-md rounded-xl border border-zinc-800 bg-zinc-950 p-6 shadow-2xl
             focus:outline-none"
    >
      <div class="flex items-start justify-between gap-4 border-b border-zinc-800 pb-4">
        <div>
          <h2 id={titleId} class="text-base font-semibold text-zinc-100">
            {title}
          </h2>
          {#if description}
            <p id={descriptionId} class="mt-1 text-xs text-zinc-400">{description}</p>
          {/if}
        </div>
        <button
          type="button"
          disabled={submitting}
          onclick={onClose}
          class="rounded border border-zinc-800 bg-zinc-900 px-2 py-1 text-xs text-zinc-400
                 transition-colors hover:border-zinc-700 hover:text-zinc-200 disabled:opacity-50"
        >
          Close
        </button>
      </div>

      {#if summaryItems.length > 0}
        <dl
          class="mt-4 space-y-2 rounded-lg border border-zinc-800 bg-zinc-900/60 px-3.5 py-3
                 text-xs"
        >
          {#each summaryItems as item, index (`${index}:${item.label}`)}
            <div class="flex flex-wrap items-baseline justify-between gap-2">
              <dt class="font-mono uppercase tracking-wider text-fg-muted">{item.label}</dt>
              <dd
                class={item.mono
                  ? "break-all font-mono text-zinc-200"
                  : "font-medium text-zinc-200"}
              >
                {item.value}
              </dd>
            </div>
          {/each}
        </dl>
      {/if}

      {#if errorMessage}
        <div
          role="alert"
          class="mt-4 rounded-lg border border-rose-500/40 bg-rose-950/50 px-3.5 py-2.5 text-xs
                 text-rose-200"
        >
          <p>{errorMessage}</p>
          {#if requiredPermission}
            <p class="mt-1.5 text-rose-300">
              Missing grant:
              <code class="rounded bg-rose-900/60 px-1.5 py-0.5 font-mono text-[11px]">
                {requiredPermission}
              </code>
            </p>
          {/if}
        </div>
      {/if}

      <form class="mt-4 space-y-4" onsubmit={handleSubmit}>
        <div class="space-y-1.5">
          <span class="block font-mono text-[11px] uppercase tracking-wider text-zinc-400">
            Step-Up Verification
          </span>
          <div class="grid grid-cols-2 gap-1 rounded-lg border border-zinc-800 bg-zinc-900 p-1">
            <button
              type="button"
              aria-pressed={method === "passkey"}
              disabled={submitting}
              onclick={() => {
                method = "passkey";
                userSelectedMethod = true;
                clearSecrets();
                errorMessage = null;
                requiredPermission = null;
              }}
              class={method === "passkey"
                ? "rounded border border-zinc-700 bg-zinc-800 py-1.5 text-xs font-medium " +
                  "text-zinc-100 transition-colors"
                : "rounded py-1.5 text-xs font-medium text-zinc-400 transition-colors " +
                  "hover:text-zinc-200"}
            >
              Passkey
            </button>
            <button
              type="button"
              aria-pressed={method === "password"}
              disabled={submitting}
              onclick={() => {
                method = "password";
                userSelectedMethod = true;
                errorMessage = null;
                requiredPermission = null;
              }}
              class={method === "password"
                ? "rounded border border-zinc-700 bg-zinc-800 py-1.5 text-xs font-medium " +
                  "text-zinc-100 transition-colors"
                : "rounded py-1.5 text-xs font-medium text-zinc-400 transition-colors " +
                  "hover:text-zinc-200"}
            >
              Password + 2FA
            </button>
          </div>
        </div>

        {#if method === "passkey"}
          {#if canUsePasskey}
            <p class="text-xs text-zinc-400">
              Your browser will prompt you to verify with a registered passkey or security key.
            </p>
          {:else if !webauthnSupported}
            <p class="text-xs text-amber-300">
              WebAuthn passkeys are not supported in this browser. Switch to Password + 2FA.
            </p>
          {:else}
            <p class="text-xs text-amber-300">
              No passkeys are registered on your account. Add one under Passkeys, or switch to
              Password + 2FA.
            </p>
          {/if}
        {:else}
          <div class="space-y-3">
            <div class="space-y-1">
              <label
                for={passwordId}
                class="block font-mono text-[11px] uppercase tracking-wider text-zinc-400"
              >
                Current Password
              </label>
              <input
                id={passwordId}
                type="password"
                autocomplete="current-password"
                required
                disabled={submitting}
                bind:value={password}
                class="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-2 text-sm
                       text-zinc-100 placeholder:text-fg-muted focus:border-amber-400/60
                       focus:outline-none disabled:opacity-50"
              />
            </div>

            <div class="space-y-1">
              <label
                for={secondFactorKindId}
                class="block font-mono text-[11px] uppercase tracking-wider text-zinc-400"
              >
                Second Factor (if enabled)
              </label>
              <select
                id={secondFactorKindId}
                disabled={submitting}
                bind:value={secondFactorKind}
                onchange={() => {
                  if (secondFactorKind === "none") {
                    secondFactorCode = "";
                  }
                }}
                class="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-2 text-sm
                       text-zinc-100 focus:border-amber-400/60 focus:outline-none
                       disabled:opacity-50"
              >
                <option value="none">None</option>
                <option value="totp">TOTP code</option>
                <option value="recovery">Recovery code</option>
              </select>
            </div>

            {#if secondFactorKind !== "none"}
              <div class="space-y-1">
                <label
                  for={secondFactorCodeId}
                  class="block font-mono text-[11px] uppercase tracking-wider text-zinc-400"
                >
                  {secondFactorKind === "totp" ? "6-Digit TOTP Code" : "Recovery Code"}
                </label>
                <input
                  id={secondFactorCodeId}
                  type="text"
                  inputmode={secondFactorKind === "totp" ? "numeric" : "text"}
                  autocomplete={secondFactorKind === "totp" ? "one-time-code" : "off"}
                  required
                  disabled={submitting}
                  bind:value={secondFactorCode}
                  placeholder={secondFactorKind === "totp" ? "123456" : "Enter recovery code"}
                  class="w-full rounded-lg border border-zinc-800 bg-zinc-900 px-3 py-2 font-mono
                         text-sm text-zinc-100 placeholder:text-fg-muted focus:border-amber-400/60
                         focus:outline-none disabled:opacity-50"
                />
              </div>
            {/if}
          </div>
        {/if}

        <div class="flex items-center justify-end gap-2.5 border-t border-zinc-800 pt-4">
          <button
            type="button"
            disabled={submitting}
            onclick={onClose}
            class="rounded-lg border border-zinc-800 bg-zinc-900 px-3.5 py-2 text-xs font-medium
                   text-zinc-300 transition-colors hover:border-zinc-700 hover:text-zinc-100
                   disabled:opacity-50"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={submitting || (method === "passkey" && !canUsePasskey)}
            class={confirmTone === "danger"
              ? "rounded-lg border border-rose-500/50 bg-rose-500/20 px-4 py-2 text-xs " +
                "font-semibold text-rose-200 transition-colors hover:bg-rose-500/30 " +
                "disabled:opacity-50"
              : "rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-zinc-950 " +
                "transition-colors hover:bg-amber-400 disabled:opacity-50"}
          >
            {#if submitting}
              Verifying...
            {:else}
              {confirmLabel}
            {/if}
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}
