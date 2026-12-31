import type { Snippet } from "svelte";
import { assertInvariant } from "$lib/invariant";

export type FormControlSize = "sm" | "md";

export const FORM_LABEL_CLASSES = {
  sm:
    "block text-[11px] font-medium text-fg-secondary transition-colors " +
    "group-focus-within:text-fg-primary",
  md:
    "block text-xs font-medium uppercase tracking-wider text-fg-secondary transition-colors " +
    "group-focus-within:text-fg-primary",
} as const satisfies Record<FormControlSize, string>;

export const FORM_FIELD_DENSITY_CLASSES = {
  md: "space-y-1.5",
  sm: "space-y-1",
} as const satisfies Record<FormControlSize, string>;

export const TEXT_CONTROL_SIZE_CLASSES = {
  sm: "px-2.5 py-1.5 text-xs",
  md: "px-3.5 py-2.5 text-sm",
} as const satisfies Record<FormControlSize, string>;

export const TEXT_CONTROL_BASE_CLASSES =
  "w-full rounded-control border border-border-control bg-canvas text-fg-primary " +
  "placeholder:text-fg-muted transition-colors focus:border-fg-primary " +
  "disabled:cursor-not-allowed disabled:opacity-60";

export type FormControlWrapperState =
  | { readonly hasWrapper: false }
  | { readonly hasWrapper: true; readonly wrapperClass: string; readonly label: null }
  | {
      readonly hasWrapper: true;
      readonly wrapperClass: string;
      readonly label: { readonly content: string | Snippet; readonly className: string };
    };

export interface FormFieldState {
  readonly densityClass: string;
  readonly labelClass: string;
  readonly className: string;
}

function assertNeverFormControlSize(value: never): never {
  throw new Error(`Invariant violation: unknown FormControlSize ${String(value)}`);
}

function assertNonEmptyIdentifier(value: string, label: string): void {
  assertInvariant(
    typeof value === "string" && value.trim().length > 0,
    `${label} must be non-empty`,
  );
}

function assertFormLabelValue(label: string | Snippet, componentName: string): void {
  assertInvariant(
    typeof label === "string" || typeof label === "function",
    `${componentName} label must be a string or snippet`,
  );
  if (typeof label === "string") {
    assertInvariant(label.trim().length > 0, `${componentName} label must be non-empty`);
  }
}

export function resolveFormControlSize(size: FormControlSize): FormControlSize {
  switch (size) {
    case "sm":
    case "md":
      return size;
    default:
      return assertNeverFormControlSize(size);
  }
}

export function resolveFormLabelClass(size: FormControlSize): string {
  return FORM_LABEL_CLASSES[resolveFormControlSize(size)];
}

export function resolveTextControlSizeClass(size: FormControlSize): string {
  return TEXT_CONTROL_SIZE_CLASSES[resolveFormControlSize(size)];
}

export function resolveFormControlWrapperState(
  id: string,
  label: string | Snippet | undefined,
  size: FormControlSize,
  wrapperClass: string,
): FormControlWrapperState {
  assertNonEmptyIdentifier(id, "FormControlWrapper id");
  if (label !== undefined) {
    assertFormLabelValue(label, "FormControlWrapper");
  }
  assertInvariant(
    typeof wrapperClass === "string",
    "FormControlWrapper wrapperClass must be a string",
  );
  const labelClass = resolveFormLabelClass(size);
  const normalizedWrapperClass = wrapperClass.trim();
  if (label !== undefined) {
    return {
      hasWrapper: true,
      wrapperClass: normalizedWrapperClass,
      label: { content: label, className: labelClass },
    };
  }
  if (normalizedWrapperClass.length > 0) {
    return {
      hasWrapper: true,
      wrapperClass: normalizedWrapperClass,
      label: null,
    };
  }
  return { hasWrapper: false };
}

export function resolveFormFieldState(
  htmlFor: string,
  label: string | Snippet,
  density: FormControlSize,
  className: string,
): FormFieldState {
  assertNonEmptyIdentifier(htmlFor, "FormField for");
  assertFormLabelValue(label, "FormField");
  assertInvariant(typeof className === "string", "FormField class must be a string");
  const validatedDensity = resolveFormControlSize(density);
  return {
    densityClass: FORM_FIELD_DENSITY_CLASSES[validatedDensity],
    labelClass: FORM_LABEL_CLASSES[validatedDensity],
    className: className.trim(),
  };
}
