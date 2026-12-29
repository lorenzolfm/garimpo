<script lang="ts">
  import SegmentedToggle from "$lib/components/ui/SegmentedToggle.svelte";
  import {
    passwordStepUpLabel,
    stepUpOptions,
    type StepUpMethod,
    type StepUpResolution,
  } from "$lib/step-up";

  interface Props {
    id: string;
    resolution: StepUpResolution;
    disabled?: boolean;
    onchange: (method: StepUpMethod) => void;
  }

  let { id, resolution, disabled = false, onchange }: Props = $props();

  const options = $derived(stepUpOptions(resolution));
  const value = $derived<StepUpMethod>(resolution.kind === "ready" ? resolution.method : "passkey");
  const passwordLabel = $derived(passwordStepUpLabel(resolution.totpEnabled));
</script>

<div class="space-y-2">
  <SegmentedToggle
    {id}
    label="Step-Up Verification"
    {options}
    {value}
    {disabled}
    tone="neutral"
    {onchange}
  />
  {#if resolution.notice === "passkey_unsupported"}
    <p class="text-xs text-status-warning-text">
      WebAuthn passkeys are not supported in this browser. Verify with {passwordLabel}.
    </p>
  {:else if resolution.notice === "passkey_not_registered"}
    <p class="text-xs text-status-warning-text">
      No passkeys registered. Add one under
      <a href="/admin/passkeys" class="underline underline-offset-2 hover:text-fg-primary">
        Passkeys
      </a>
      or verify with {passwordLabel}.
    </p>
  {:else if resolution.notice === "passkey_unknown"}
    <p class="text-xs text-status-warning-text">
      Passkey status unavailable. Verify with {passwordLabel}.
    </p>
  {:else if resolution.notice === "password_requires_totp"}
    <p class="text-xs text-status-warning-text">
      Password verification requires TOTP while passkeys are registered. Verify with a passkey or
      enable TOTP under
      <a href="/admin/totp" class="underline underline-offset-2 hover:text-fg-primary">
        TOTP 2FA
      </a>.
    </p>
  {:else if resolution.notice === "browser_unsupported_and_password_requires_totp"}
    <p class="text-xs text-status-warning-text">
      WebAuthn passkeys are not supported in this browser, and password verification requires TOTP
      while passkeys are registered. Use a WebAuthn-capable browser or enable TOTP under
      <a href="/admin/totp" class="underline underline-offset-2 hover:text-fg-primary">
        TOTP 2FA
      </a>.
    </p>
  {/if}
</div>
