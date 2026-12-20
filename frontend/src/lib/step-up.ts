import type { SegmentedToggleOption } from "$lib/components/ui";

export type StepUpMethod = "passkey" | "password";

export type WebAuthnSupport = "checking" | "supported" | "unsupported";

export type PasskeyAvailability =
  "available" | "checking" | "unsupported" | "not_registered" | "unknown";

// `hasPasskeys` is null when the server could not list the admin's passkeys.
export function passkeyAvailability(
  support: WebAuthnSupport,
  hasPasskeys: boolean | null,
): PasskeyAvailability {
  if (support === "unsupported") {
    return "unsupported";
  }
  if (hasPasskeys === null) {
    return "unknown";
  }
  if (!hasPasskeys) {
    return "not_registered";
  }
  return support === "supported" ? "available" : "checking";
}

export function usableStepUpMethod(
  preferred: StepUpMethod,
  availability: PasskeyAvailability,
): StepUpMethod {
  return availability === "available" ? preferred : "password";
}

export function passwordStepUpLabel(totpEnabled: boolean): string {
  return totpEnabled ? "Password + 2FA" : "Password";
}

export function stepUpOptions(
  availability: PasskeyAvailability,
  totpEnabled: boolean,
): readonly SegmentedToggleOption<StepUpMethod>[] {
  return [
    { value: "passkey", label: "Passkey", disabled: availability !== "available" },
    { value: "password", label: passwordStepUpLabel(totpEnabled) },
  ];
}
