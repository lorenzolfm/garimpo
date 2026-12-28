import { resolveFormControlSize, type FormControlSize } from "$lib/components/ui/form-control";
import { assertInvariant, assertNever } from "$lib/invariant";

export type RequiredSecondFactorKind = "totp" | "recovery";
export type OptionalSecondFactorKind = "none" | RequiredSecondFactorKind;
export type SecondFactorLayout = "stacked" | "grid" | "inline";

const WHITESPACE_OR_CONTROL_PATTERN = /[\s\u0000-\u001f\u007f]/;

export const DEFAULT_KIND_LABEL = "Second Factor";
export const DEFAULT_NONE_OPTION_LABEL = "None";
export const DEFAULT_TOTP_OPTION_LABEL = "Authenticator code (TOTP)";
export const DEFAULT_RECOVERY_OPTION_LABEL = "One-time recovery code";
export const DEFAULT_TOTP_LABEL = "6-digit TOTP code";
export const DEFAULT_RECOVERY_LABEL = "Recovery code";
export const DEFAULT_TOTP_PLACEHOLDER = "123456";
export const DEFAULT_RECOVERY_PLACEHOLDER = "XXXX-XXXX-XXXX-XXXX";

export interface SecondFactorFieldsInput {
  readonly kind?: OptionalSecondFactorKind;
  readonly code?: string;
  readonly enabled?: boolean;
  readonly hiddenFallback?: boolean;
  readonly allowNone?: boolean;
  readonly size?: FormControlSize;
  readonly disabled?: boolean;
  readonly layout?: SecondFactorLayout;
  readonly kindId: string;
  readonly codeId: string;
  readonly kindName?: string;
  readonly codeName?: string;
  readonly kindLabel?: string;
  readonly noneOptionLabel?: string;
  readonly totpOptionLabel?: string;
  readonly recoveryOptionLabel?: string;
  readonly totpLabel?: string;
  readonly recoveryLabel?: string;
  readonly totpPlaceholder?: string;
  readonly recoveryPlaceholder?: string;
  readonly onKindChange?: unknown;
}

export interface SecondFactorCodeFieldState {
  readonly label: string;
  readonly autocomplete: "one-time-code" | "off";
  readonly inputmode: "numeric" | "text";
  readonly placeholder: string;
}

export type SecondFactorLayoutState =
  | { readonly layout: "inline" }
  | {
      readonly layout: "stacked" | "grid";
      readonly containerClass: string;
      readonly codeFieldClass: string;
    };

export type SecondFactorFieldsState =
  | { readonly mode: "omitted" }
  | { readonly mode: "hidden_fallback"; readonly kindName: string }
  | {
      readonly mode: "visible";
      readonly kind: OptionalSecondFactorKind;
      readonly noneOptionLabel: string | null;
      readonly size: FormControlSize;
      readonly disabled: boolean;
      readonly kindId: string;
      readonly codeId: string;
      readonly kindName: string | undefined;
      readonly codeName: string | undefined;
      readonly kindLabel: string;
      readonly totpOptionLabel: string;
      readonly recoveryOptionLabel: string;
      readonly layoutState: SecondFactorLayoutState;
      readonly codeField: SecondFactorCodeFieldState | null;
    };

function assertControlIdentifier(value: unknown, fieldName: string): string {
  assertInvariant(typeof value === "string", `SecondFactorFields ${fieldName} must be a string`);
  assertInvariant(value.length > 0, `SecondFactorFields ${fieldName} must be non-empty`);
  assertInvariant(
    !WHITESPACE_OR_CONTROL_PATTERN.test(value),
    `SecondFactorFields ${fieldName} must not contain whitespace or control characters`,
  );
  return value;
}

function assertNonEmptyText(value: unknown, fieldName: string): string {
  assertInvariant(typeof value === "string", `SecondFactorFields ${fieldName} must be a string`);
  const trimmed = value.trim();
  assertInvariant(trimmed.length > 0, `SecondFactorFields ${fieldName} must be non-empty`);
  return trimmed;
}

export function parseSecondFactorKind(raw: string, allowNone: false): RequiredSecondFactorKind;
export function parseSecondFactorKind(raw: string, allowNone: true): OptionalSecondFactorKind;
export function parseSecondFactorKind(raw: string, allowNone: boolean): OptionalSecondFactorKind;
export function parseSecondFactorKind(raw: string, allowNone: boolean): OptionalSecondFactorKind {
  assertInvariant(typeof raw === "string", "SecondFactorFields kind must be a string");
  assertInvariant(typeof allowNone === "boolean", "SecondFactorFields allowNone must be a boolean");

  switch (raw) {
    case "totp":
    case "recovery":
      return raw;
    case "none":
      assertInvariant(
        allowNone,
        'SecondFactorFields kind "none" is not allowed when allowNone is false',
      );
      return "none";
    default:
      assertInvariant(false, `SecondFactorFields unknown kind: ${raw}`);
  }
}

function resolveLayoutState(
  layout: SecondFactorLayout,
  size: FormControlSize,
): SecondFactorLayoutState {
  const validatedSize = resolveFormControlSize(size);
  switch (layout) {
    case "inline":
      return { layout: "inline" };
    case "stacked":
      return {
        layout: "stacked",
        containerClass: "space-y-2 border-t border-border-subtle pt-4",
        codeFieldClass: "pt-1",
      };
    case "grid":
      return {
        layout: "grid",
        containerClass:
          validatedSize === "sm" ? "grid gap-3 sm:grid-cols-2" : "grid gap-4 sm:grid-cols-2",
        codeFieldClass: "",
      };
    default:
      return assertNever(layout, "SecondFactorLayout");
  }
}

function resolveCodeFieldState(
  kind: OptionalSecondFactorKind,
  allowNone: boolean,
  totpLabel: string,
  recoveryLabel: string,
  totpPlaceholder: string,
  recoveryPlaceholder: string,
): SecondFactorCodeFieldState | null {
  assertInvariant(typeof allowNone === "boolean", "SecondFactorFields allowNone must be a boolean");
  switch (kind) {
    case "none":
      assertInvariant(
        allowNone,
        'SecondFactorFields kind "none" is not allowed when allowNone is false',
      );
      return null;
    case "totp":
      return {
        label: totpLabel,
        autocomplete: "one-time-code",
        inputmode: "numeric",
        placeholder: totpPlaceholder,
      };
    case "recovery":
      return {
        label: recoveryLabel,
        autocomplete: "off",
        inputmode: "text",
        placeholder: recoveryPlaceholder,
      };
    default:
      return assertNever(kind, "OptionalSecondFactorKind");
  }
}

export function resolveSecondFactorFieldsState(
  input: SecondFactorFieldsInput,
): SecondFactorFieldsState {
  const enabled = input.enabled === undefined ? true : input.enabled;
  const hiddenFallback = input.hiddenFallback === undefined ? false : input.hiddenFallback;
  const allowNone = input.allowNone === undefined ? false : input.allowNone;
  const disabled = input.disabled === undefined ? false : input.disabled;
  const rawSize = input.size === undefined ? "md" : input.size;
  const rawLayout = input.layout === undefined ? "stacked" : input.layout;

  assertInvariant(typeof enabled === "boolean", "SecondFactorFields enabled must be a boolean");
  assertInvariant(
    typeof hiddenFallback === "boolean",
    "SecondFactorFields hiddenFallback must be a boolean",
  );
  assertInvariant(typeof allowNone === "boolean", "SecondFactorFields allowNone must be a boolean");
  assertInvariant(typeof disabled === "boolean", "SecondFactorFields disabled must be a boolean");
  assertInvariant(
    input.code === undefined || typeof input.code === "string",
    "SecondFactorFields code must be a string when provided",
  );
  assertInvariant(
    input.onKindChange === undefined || typeof input.onKindChange === "function",
    "SecondFactorFields onKindChange must be a function when provided",
  );

  const kindId = assertControlIdentifier(input.kindId, "kindId");
  const codeId = assertControlIdentifier(input.codeId, "codeId");
  assertInvariant(kindId !== codeId, "SecondFactorFields kindId and codeId must be distinct");

  const hasKindName = input.kindName !== undefined;
  const hasCodeName = input.codeName !== undefined;
  assertInvariant(
    hasKindName === hasCodeName,
    "SecondFactorFields kindName and codeName must both be provided or both omitted",
  );

  let kindName: string | undefined;
  let codeName: string | undefined;
  if (hasKindName) {
    kindName = assertControlIdentifier(input.kindName, "kindName");
    codeName = assertControlIdentifier(input.codeName, "codeName");
    assertInvariant(
      kindName !== codeName,
      "SecondFactorFields kindName and codeName must be distinct",
    );
  }

  if (hiddenFallback) {
    assertInvariant(
      kindName !== undefined,
      "SecondFactorFields hiddenFallback requires kindName and codeName",
    );
  }

  const size = resolveFormControlSize(rawSize);
  const layoutState = resolveLayoutState(rawLayout, size);
  const rawKind = input.kind === undefined ? (allowNone ? "none" : "totp") : input.kind;
  const kind = parseSecondFactorKind(rawKind, allowNone);

  const kindLabel = assertNonEmptyText(
    input.kindLabel === undefined ? DEFAULT_KIND_LABEL : input.kindLabel,
    "kindLabel",
  );
  const totpOptionLabel = assertNonEmptyText(
    input.totpOptionLabel === undefined ? DEFAULT_TOTP_OPTION_LABEL : input.totpOptionLabel,
    "totpOptionLabel",
  );
  const recoveryOptionLabel = assertNonEmptyText(
    input.recoveryOptionLabel === undefined
      ? DEFAULT_RECOVERY_OPTION_LABEL
      : input.recoveryOptionLabel,
    "recoveryOptionLabel",
  );
  const totpLabel = assertNonEmptyText(
    input.totpLabel === undefined ? DEFAULT_TOTP_LABEL : input.totpLabel,
    "totpLabel",
  );
  const recoveryLabel = assertNonEmptyText(
    input.recoveryLabel === undefined ? DEFAULT_RECOVERY_LABEL : input.recoveryLabel,
    "recoveryLabel",
  );
  const totpPlaceholder = assertNonEmptyText(
    input.totpPlaceholder === undefined ? DEFAULT_TOTP_PLACEHOLDER : input.totpPlaceholder,
    "totpPlaceholder",
  );
  const recoveryPlaceholder = assertNonEmptyText(
    input.recoveryPlaceholder === undefined
      ? DEFAULT_RECOVERY_PLACEHOLDER
      : input.recoveryPlaceholder,
    "recoveryPlaceholder",
  );

  let noneOptionLabel: string | null = null;
  if (allowNone) {
    const rawNoneLabel =
      input.noneOptionLabel === undefined ? DEFAULT_NONE_OPTION_LABEL : input.noneOptionLabel;
    noneOptionLabel = assertNonEmptyText(rawNoneLabel, "noneOptionLabel");
  } else {
    assertInvariant(
      input.noneOptionLabel === undefined,
      "SecondFactorFields noneOptionLabel is only allowed when allowNone is true",
    );
  }

  if (!enabled) {
    if (hiddenFallback) {
      assertInvariant(
        kindName !== undefined,
        "SecondFactorFields hiddenFallback requires a non-empty kindName",
      );
      return { mode: "hidden_fallback", kindName };
    }
    return { mode: "omitted" };
  }

  const codeField = resolveCodeFieldState(
    kind,
    allowNone,
    totpLabel,
    recoveryLabel,
    totpPlaceholder,
    recoveryPlaceholder,
  );
  if (!allowNone) {
    assertInvariant(
      codeField !== null,
      "SecondFactorFields codeField must be present when allowNone is false",
    );
  }

  return {
    mode: "visible",
    kind,
    noneOptionLabel,
    size,
    disabled,
    kindId,
    codeId,
    kindName,
    codeName,
    kindLabel,
    totpOptionLabel,
    recoveryOptionLabel,
    layoutState,
    codeField,
  };
}
