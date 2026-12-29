import type { Snippet } from "svelte";

export type FormControlSize = "sm" | "md";

export const FORM_LABEL_CLASSES = {
  sm:
    "block text-[11px] font-medium text-fg-secondary transition-colors " +
    "group-focus-within:text-fg-primary",
  md:
    "block text-xs font-medium uppercase tracking-wider text-fg-secondary transition-colors " +
    "group-focus-within:text-fg-primary",
} as const satisfies Record<FormControlSize, string>;

export const TEXT_CONTROL_SIZE_CLASSES = {
  sm: "px-2.5 py-1.5 text-xs",
  md: "px-3.5 py-2.5 text-sm",
} as const satisfies Record<FormControlSize, string>;

export const TEXT_CONTROL_BASE_CLASSES =
  "w-full rounded-control border border-border-control bg-canvas text-fg-primary " +
  "placeholder:text-fg-muted transition-colors focus:border-fg-primary " +
  "disabled:cursor-not-allowed disabled:opacity-60";

export interface FormControlWrapperState {
  readonly hasWrapper: boolean;
  readonly labelClass: string;
  readonly wrapperClass: string;
}

function assertNeverFormControlSize(value: never): never {
  throw new Error(`Invariant violation: unknown FormControlSize ${String(value)}`);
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
  if (typeof id !== "string" || id.trim().length === 0) {
    throw new Error("Invariant violation: FormControlWrapper id must be non-empty");
  }
  if (label !== undefined && typeof label !== "string" && typeof label !== "function") {
    throw new Error("Invariant violation: FormControlWrapper label must be a string or snippet");
  }
  if (typeof label === "string" && label.trim().length === 0) {
    throw new Error("Invariant violation: FormControlWrapper label must be non-empty");
  }
  if (typeof wrapperClass !== "string") {
    throw new Error("Invariant violation: FormControlWrapper wrapperClass must be a string");
  }
  const labelClass = resolveFormLabelClass(size);
  const normalizedWrapperClass = wrapperClass.trim();
  return {
    hasWrapper: label !== undefined || normalizedWrapperClass.length > 0,
    labelClass,
    wrapperClass: normalizedWrapperClass,
  };
}
