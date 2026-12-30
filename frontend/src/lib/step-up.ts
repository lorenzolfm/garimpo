import type { SegmentedToggleOption } from "$lib/components/ui/SegmentedToggle.svelte";
import { assertInvariant as invariant, assertNever } from "$lib/invariant";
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

export type StepUpModalComponent = typeof import("$lib/components/StepUpModal.svelte").default;

export class StepUpActionError extends Error {
  readonly requiredPermission?: string;

  constructor(message: string, requiredPermission?: string) {
    super(message);
    this.name = "StepUpActionError";
    this.requiredPermission = requiredPermission;
  }
}

export type StepUpMethod = "passkey" | "password";

export type WebAuthnSupport = "checking" | "supported" | "unsupported";

export type PasskeyEnrollment = "registered" | "none" | "unknown";

export type StepUpNotice =
  | "none"
  | "passkey_unsupported"
  | "passkey_not_registered"
  | "passkey_unknown"
  | "password_requires_totp"
  | "browser_unsupported_and_password_requires_totp";

export type StepUpResolution =
  | {
      readonly kind: "ready";
      readonly method: StepUpMethod;
      readonly passkeyEnabled: boolean;
      readonly passwordEnabled: boolean;
      readonly totpEnabled: boolean;
      readonly notice: StepUpNotice;
    }
  | {
      readonly kind: "checking";
      readonly passkeyEnabled: false;
      readonly passwordEnabled: false;
      readonly totpEnabled: false;
      readonly notice: "password_requires_totp";
    }
  | {
      readonly kind: "blocked";
      readonly passkeyEnabled: false;
      readonly passwordEnabled: false;
      readonly totpEnabled: false;
      readonly notice: "browser_unsupported_and_password_requires_totp";
    };

function isStepUpMethod(value: unknown): value is StepUpMethod {
  return value === "passkey" || value === "password";
}

function isWebAuthnSupport(value: unknown): value is WebAuthnSupport {
  return value === "checking" || value === "supported" || value === "unsupported";
}

function isPasskeyEnrollment(value: unknown): value is PasskeyEnrollment {
  return value === "registered" || value === "none" || value === "unknown";
}

export function passwordStepUpLabel(totpEnabled: boolean): string {
  invariant(typeof totpEnabled === "boolean", "totpEnabled must be a boolean");
  return totpEnabled ? "Password + 2FA" : "Password";
}

export function stepUpMethodLabel(method: StepUpMethod, totpEnabled: boolean): string {
  invariant(isStepUpMethod(method), `unknown StepUpMethod ${String(method)}`);
  invariant(typeof totpEnabled === "boolean", "totpEnabled must be a boolean");
  return method === "passkey" ? "Passkey" : passwordStepUpLabel(totpEnabled);
}

function resolveReadyNotice(
  support: WebAuthnSupport,
  enrollment: PasskeyEnrollment,
  totpEnabled: boolean,
): StepUpNotice {
  if (enrollment === "registered" && !totpEnabled) {
    invariant(support === "supported", "passkey-only ready state requires supported WebAuthn");
    return "password_requires_totp";
  }
  if (support === "unsupported") {
    return "passkey_unsupported";
  }
  switch (enrollment) {
    case "none":
      return "passkey_not_registered";
    case "unknown":
      return "passkey_unknown";
    case "registered":
      return "none";
    default:
      return assertNever(enrollment, "step-up variant");
  }
}

export function resolveStepUp(
  support: WebAuthnSupport,
  enrollment: PasskeyEnrollment,
  totpEnabled: boolean,
  preferred: StepUpMethod = "passkey",
): StepUpResolution {
  invariant(isWebAuthnSupport(support), `unknown WebAuthnSupport ${String(support)}`);
  invariant(isPasskeyEnrollment(enrollment), `unknown PasskeyEnrollment ${String(enrollment)}`);
  invariant(typeof totpEnabled === "boolean", "totpEnabled must be a boolean");
  invariant(isStepUpMethod(preferred), `unknown StepUpMethod ${String(preferred)}`);

  const passkeyEnabled = enrollment === "registered" && support === "supported";
  const passwordEnabled = totpEnabled || enrollment !== "registered";

  if (!passkeyEnabled && !passwordEnabled) {
    invariant(enrollment === "registered", "unavailable step-up requires registered passkeys");
    invariant(!totpEnabled, "unavailable step-up requires TOTP to be disabled");
    invariant(support !== "supported", "supported WebAuthn must enable passkey step-up");
    if (support === "checking") {
      return {
        kind: "checking",
        passkeyEnabled: false,
        passwordEnabled: false,
        totpEnabled: false,
        notice: "password_requires_totp",
      };
    }
    return {
      kind: "blocked",
      passkeyEnabled: false,
      passwordEnabled: false,
      totpEnabled: false,
      notice: "browser_unsupported_and_password_requires_totp",
    };
  }

  let method: StepUpMethod;
  if (preferred === "passkey" && passkeyEnabled) {
    method = "passkey";
  } else if (preferred === "password" && passwordEnabled) {
    method = "password";
  } else {
    method = passkeyEnabled ? "passkey" : "password";
  }

  if (method === "passkey") {
    invariant(passkeyEnabled, "resolved passkey method must be enabled");
  } else {
    invariant(passwordEnabled, "resolved password method must be enabled");
  }
  if (enrollment === "registered" && !totpEnabled) {
    invariant(method === "passkey", "passkey-only account must not resolve to password");
  }

  return {
    kind: "ready",
    method,
    passkeyEnabled,
    passwordEnabled,
    totpEnabled,
    notice: resolveReadyNotice(support, enrollment, totpEnabled),
  };
}

export function canTriggerStepUp(resolution: StepUpResolution): boolean {
  invariant(resolution !== null, "StepUpResolution must not be null");
  invariant(typeof resolution === "object", "StepUpResolution must be an object");
  switch (resolution.kind) {
    case "ready":
      invariant(
        resolution.passkeyEnabled || resolution.passwordEnabled,
        "ready StepUpResolution must enable at least one method",
      );
      return true;
    case "checking":
    case "blocked":
      invariant(!resolution.passkeyEnabled, "non-ready StepUpResolution must disable passkey");
      invariant(!resolution.passwordEnabled, "non-ready StepUpResolution must disable password");
      return false;
    default:
      return assertNever(resolution, "StepUpResolution");
  }
}

export function isMethodEnabled(resolution: StepUpResolution, method: StepUpMethod): boolean {
  invariant(isStepUpMethod(method), `unknown StepUpMethod ${String(method)}`);
  return method === "passkey" ? resolution.passkeyEnabled : resolution.passwordEnabled;
}

export function stepUpOptions(
  resolution: StepUpResolution,
): readonly SegmentedToggleOption<StepUpMethod>[] {
  if (resolution.kind === "ready") {
    invariant(
      resolution.passkeyEnabled || resolution.passwordEnabled,
      "ready StepUpResolution must enable at least one method",
    );
  } else {
    invariant(!resolution.passkeyEnabled, "non-ready StepUpResolution must disable passkey");
    invariant(!resolution.passwordEnabled, "non-ready StepUpResolution must disable password");
  }
  return [
    { value: "passkey", label: "Passkey", disabled: !resolution.passkeyEnabled },
    {
      value: "password",
      label: passwordStepUpLabel(resolution.totpEnabled),
      disabled: !resolution.passwordEnabled,
    },
  ];
}
