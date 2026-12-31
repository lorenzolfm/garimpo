import { assertInvariant, assertNever } from "$lib/invariant";
import type { WebAuthnSupport } from "$lib/step-up";

export type PendingLoginAuth = "idle" | "password" | "passkey";

export type LoginPasskeyCardState =
  | { readonly visible: false }
  | {
      readonly visible: true;
      readonly description: string;
      readonly buttonLabel: string;
      readonly buttonDisabled: boolean;
    };

export type LoginErrorState =
  | { readonly kind: "none" }
  | { readonly kind: "passkey"; readonly message: string }
  | { readonly kind: "password"; readonly message: string };

export type RemoveDisclosureOverride<TForm> =
  | { readonly forForm: TForm; readonly state: "closed" }
  | { readonly forForm: TForm; readonly state: "open"; readonly credentialId: string };

export type RemoveErrorPlacement =
  | { readonly kind: "none" }
  | { readonly kind: "banner"; readonly message: string }
  | { readonly kind: "inline"; readonly credentialId: string; readonly message: string };

export interface PasskeyRemoveFormLike {
  readonly removed?: boolean;
  readonly removeCredentialId?: string;
  readonly removeError?: string;
}

export interface PasskeyRemoveState {
  readonly activeRemoveId: string | null;
  readonly errorPlacement: RemoveErrorPlacement;
}

function isWebAuthnSupport(value: unknown): value is WebAuthnSupport {
  return value === "checking" || value === "supported" || value === "unsupported";
}

function isPendingLoginAuth(value: unknown): value is PendingLoginAuth {
  return value === "idle" || value === "password" || value === "passkey";
}

export function resolveLoginPasskeyCard(
  support: WebAuthnSupport,
  pendingAuth: PendingLoginAuth,
): LoginPasskeyCardState {
  assertInvariant(isWebAuthnSupport(support), `unknown WebAuthnSupport ${String(support)}`);
  assertInvariant(
    isPendingLoginAuth(pendingAuth),
    `unknown PendingLoginAuth ${String(pendingAuth)}`,
  );
  assertInvariant(
    support === "supported" || pendingAuth !== "passkey",
    "passkey login cannot be pending without supported WebAuthn",
  );

  switch (support) {
    case "unsupported":
      return { visible: false };
    case "checking":
      return {
        visible: true,
        description: "Checking browser passkey support...",
        buttonLabel: "Checking...",
        buttonDisabled: true,
      };
    case "supported":
      return {
        visible: true,
        description: "Authenticate directly with a registered security key.",
        buttonLabel: pendingAuth === "passkey" ? "Waiting..." : "Sign in with passkey",
        buttonDisabled: pendingAuth !== "idle",
      };
    default:
      return assertNever(support, "WebAuthnSupport");
  }
}

export function resolveLoginError<TForm extends { readonly error?: string } | null>(
  form: TForm,
  dismissedForm: TForm,
  passkeyError: string | null,
): LoginErrorState {
  assertInvariant(
    passkeyError === null || typeof passkeyError === "string",
    "passkeyError must be a string or null",
  );

  if (passkeyError !== null && passkeyError.length > 0) {
    return { kind: "passkey", message: passkeyError };
  }
  if (form !== null && form !== dismissedForm && form.error && form.error.length > 0) {
    return { kind: "password", message: form.error };
  }
  return { kind: "none" };
}

export function resolvePasskeyRemoveState<TForm extends PasskeyRemoveFormLike | null>(
  form: TForm,
  override: RemoveDisclosureOverride<TForm> | null,
  passkeyIds: ReadonlySet<string>,
): PasskeyRemoveState {
  assertInvariant(passkeyIds instanceof Set, "passkeyIds must be a Set");

  let result: PasskeyRemoveState;
  if (override !== null && override.forForm === form) {
    if (override.state === "open") {
      assertInvariant(
        override.credentialId.length > 0,
        "open RemoveDisclosureOverride requires a non-empty credentialId",
      );
      result = {
        activeRemoveId: passkeyIds.has(override.credentialId) ? override.credentialId : null,
        errorPlacement: { kind: "none" },
      };
    } else if (override.state === "closed") {
      result = {
        activeRemoveId: null,
        errorPlacement: { kind: "none" },
      };
    } else {
      return assertNever(override, "RemoveDisclosureOverride");
    }
  } else if (form === null || form.removed) {
    result = {
      activeRemoveId: null,
      errorPlacement: { kind: "none" },
    };
  } else {
    const serverId = form.removeCredentialId ?? "";
    const hasMatchingRow = serverId.length > 0 && passkeyIds.has(serverId);
    const removeError = form.removeError ?? "";

    if (removeError.length > 0) {
      if (hasMatchingRow) {
        result = {
          activeRemoveId: serverId,
          errorPlacement: { kind: "inline", credentialId: serverId, message: removeError },
        };
      } else {
        result = {
          activeRemoveId: null,
          errorPlacement: { kind: "banner", message: removeError },
        };
      }
    } else {
      result = {
        activeRemoveId: hasMatchingRow ? serverId : null,
        errorPlacement: { kind: "none" },
      };
    }
  }

  if (result.activeRemoveId !== null) {
    assertInvariant(
      passkeyIds.has(result.activeRemoveId),
      "activeRemoveId must reference an existing passkey row",
    );
  }
  if (result.errorPlacement.kind === "inline") {
    assertInvariant(
      result.activeRemoveId === result.errorPlacement.credentialId,
      "inline removal error must match the open removal row",
    );
    assertInvariant(
      result.errorPlacement.message.length > 0,
      "inline removal error message must be non-empty",
    );
  } else if (result.errorPlacement.kind === "banner") {
    assertInvariant(
      result.errorPlacement.message.length > 0,
      "banner removal error message must be non-empty",
    );
  }

  return result;
}

export function canDismissPasskeyRemove(activeRemoveId: string | null, removing: boolean): boolean {
  assertInvariant(
    activeRemoveId === null || typeof activeRemoveId === "string",
    "activeRemoveId must be a string or null",
  );
  if (activeRemoveId !== null) {
    assertInvariant(activeRemoveId.length > 0, "activeRemoveId must be non-empty");
  }
  assertInvariant(typeof removing === "boolean", "removing must be a boolean");
  return activeRemoveId !== null && !removing;
}
