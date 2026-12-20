<script lang="ts">
  import { SegmentedToggle } from "$lib/components/ui";
  import {
    passwordStepUpLabel,
    stepUpOptions,
    type PasskeyAvailability,
    type StepUpMethod,
  } from "$lib/step-up";

  interface Props {
    id: string;
    method: StepUpMethod;
    availability: PasskeyAvailability;
    totpEnabled: boolean;
    disabled?: boolean;
    onchange: (method: StepUpMethod) => void;
  }

  let { id, method, availability, totpEnabled, disabled = false, onchange }: Props = $props();

  const passwordLabel = $derived(passwordStepUpLabel(totpEnabled));
</script>

<div class="space-y-2">
  <SegmentedToggle
    {id}
    label="Step-Up Verification"
    options={stepUpOptions(availability, totpEnabled)}
    value={method}
    {disabled}
    tone="neutral"
    {onchange}
  />
  {#if availability === "unsupported"}
    <p class="text-xs text-status-warning-text">
      WebAuthn passkeys are not supported in this browser. Verify with {passwordLabel}.
    </p>
  {:else if availability === "not_registered"}
    <p class="text-xs text-status-warning-text">
      No passkeys registered. Add one under
      <a href="/admin/passkeys" class="underline underline-offset-2 hover:text-fg-primary">
        Passkeys
      </a>
      or verify with {passwordLabel}.
    </p>
  {:else if availability === "unknown"}
    <p class="text-xs text-status-warning-text">
      Passkey status unavailable. Verify with {passwordLabel}.
    </p>
  {/if}
</div>
