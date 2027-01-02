import type { Snippet } from "svelte";
import type { ClassValue } from "svelte/elements";
import { assertInvariant } from "$lib/invariant";

export type FormControlSize = "sm" | "md";

const CLASS_VALUE_NODES_MAX = 64;
const CLASS_LIMIT_ERROR = `Control class value exceeded ${CLASS_VALUE_NODES_MAX} nodes`;
const MIN_HEIGHT_TOKENS_MAX = 64;
const MIN_HEIGHT_TOKEN = /(?:^|\s)(!?sm:)?!?min-h-(\S+?)!?(?=\s|$)/g;

export const CONTROL_HEIGHT_CLASSES = {
  sm: "min-h-11 sm:min-h-9",
  md: "min-h-11 sm:min-h-10",
  custom: "min-h-11",
} as const satisfies Record<FormControlSize | "custom", string>;

type ControlHeight = keyof typeof CONTROL_HEIGHT_CLASSES;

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

const ARIA_IDS_MAX = 16;

export const TEXT_CONTROL_BASE_CLASSES =
  "w-full rounded-control border border-border-control bg-canvas text-fg-primary " +
  "placeholder:text-fg-muted transition-colors focus:border-fg-primary " +
  "aria-[invalid=true]:border-status-error-dot " +
  "aria-[invalid=true]:focus:border-status-error-dot " +
  "disabled:cursor-not-allowed disabled:opacity-60";

export function joinAriaIds(
  ...ids: readonly (string | false | null | undefined)[]
): string | undefined {
  assertInvariant(
    ids.length <= ARIA_IDS_MAX,
    `joinAriaIds received ${ids.length} ids, exceeding ${ARIA_IDS_MAX}`,
  );
  const joined: string[] = [];
  for (let index = 0; index < ids.length; index += 1) {
    const id = ids[index];
    if (id === false || id === null || id === undefined || id === "") {
      continue;
    }
    assertInvariant(
      typeof id === "string",
      `joinAriaIds argument ${index} must be a string, false, null, or undefined`,
    );
    assertInvariant(
      !/\s/.test(id),
      `joinAriaIds id ${JSON.stringify(id)} must not contain whitespace`,
    );
    assertInvariant(!joined.includes(id), `joinAriaIds received duplicate id ${id}`);
    joined.push(id);
  }
  return joined.length > 0 ? joined.join(" ") : undefined;
}

function isDisabledElement(element: HTMLElement): boolean {
  return (
    ("disabled" in element && element.disabled === true) || element.matches?.(":disabled") === true
  );
}

export function focusElementById(
  elementId: string,
  options?: { readonly preventScroll?: boolean },
): boolean {
  assertInvariant(
    typeof elementId === "string" && elementId.length > 0 && !/\s/.test(elementId),
    "focusElementById elementId must be non-empty without whitespace",
  );
  if (typeof document === "undefined") {
    return false;
  }
  const target = document.getElementById(elementId);
  if (!(target instanceof HTMLElement) || isDisabledElement(target)) {
    return false;
  }
  if (options?.preventScroll) {
    target.focus({ preventScroll: true });
  } else {
    target.focus();
  }
  return true;
}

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

export function resolveControlHeightClasses(
  size: FormControlSize,
  value: ClassValue,
): (typeof CONTROL_HEIGHT_CLASSES)[ControlHeight] {
  let height: ControlHeight = resolveFormControlSize(size);
  const stack: ClassValue[] = [value];
  let remaining = CLASS_VALUE_NODES_MAX;
  let tokens = 0;

  while (stack.length > 0) {
    assertInvariant(remaining > 0, CLASS_LIMIT_ERROR);
    remaining -= 1;
    const current = stack.pop();
    if (typeof current === "string") {
      for (const [, breakpoint, value] of current.matchAll(MIN_HEIGHT_TOKEN)) {
        tokens += 1;
        assertInvariant(tokens <= MIN_HEIGHT_TOKENS_MAX, "Too many min-height utilities");
        const spacing = Number(value);
        if (breakpoint || !Number.isFinite(spacing) || spacing > 10) {
          height = "custom";
        } else if (height === "sm" && spacing === 10) {
          height = "md";
        }
      }
    } else if (Array.isArray(current)) {
      assertInvariant(current.length <= remaining - stack.length, CLASS_LIMIT_ERROR);
      stack.push(...current);
    } else if (current && typeof current === "object") {
      for (const key in current) {
        assertInvariant(stack.length < remaining, CLASS_LIMIT_ERROR);
        stack.push(current[key] ? key : "");
      }
    }
  }

  return CONTROL_HEIGHT_CLASSES[height];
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
