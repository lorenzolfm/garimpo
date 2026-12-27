export type FormControlSize = "sm" | "md";

export const FORM_LABEL_CLASSES = {
  sm: "block text-[11px] font-medium text-fg-secondary",
  md: "block text-[11px] font-semibold uppercase tracking-wider text-fg-secondary",
} as const satisfies Record<FormControlSize, string>;

export const TEXT_CONTROL_SIZE_CLASSES = {
  sm: "px-2.5 py-1.5 text-xs",
  md: "px-3.5 py-2.5 text-sm",
} as const satisfies Record<FormControlSize, string>;

export const TEXT_CONTROL_BASE_CLASSES =
  "w-full rounded-control border border-border-control bg-canvas text-fg-primary " +
  "placeholder:text-fg-muted transition-colors focus:border-fg-primary " +
  "disabled:cursor-not-allowed disabled:opacity-60";
