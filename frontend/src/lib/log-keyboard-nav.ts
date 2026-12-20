export interface RovingNavKeyOptions {
  readonly visibleKeys: readonly string[];
  readonly focusedKey: string | null;
  readonly preferredKeys: readonly string[];
}

export function resolveRovingNavKey(options: RovingNavKeyOptions): string | null {
  const { visibleKeys, focusedKey, preferredKeys } = options;
  if (visibleKeys.length === 0) {
    return null;
  }
  const visible = new Set(visibleKeys);
  if (focusedKey !== null && visible.has(focusedKey)) {
    return focusedKey;
  }
  for (const key of preferredKeys) {
    if (visible.has(key)) {
      return key;
    }
  }
  return visibleKeys[0];
}

export interface HorizontalLogNavContext {
  readonly key: string;
  readonly isGroupHeader: boolean;
  readonly groupId: string | null;
  readonly expanded: boolean;
  readonly hasVisibleChild: boolean;
  readonly parentGroupId: string | null;
}

export type HorizontalLogNavAction =
  | { readonly type: "none" }
  | { readonly type: "expand"; readonly groupId: string }
  | { readonly type: "collapse"; readonly groupId: string }
  | { readonly type: "focus-first-child"; readonly groupId: string }
  | { readonly type: "focus-parent"; readonly groupId: string };

export function resolveHorizontalLogNav(ctx: HorizontalLogNavContext): HorizontalLogNavAction {
  if (ctx.key === "ArrowRight") {
    if (!ctx.isGroupHeader || ctx.groupId === null) {
      return { type: "none" };
    }
    if (!ctx.expanded) {
      return { type: "expand", groupId: ctx.groupId };
    }
    if (ctx.hasVisibleChild) {
      return { type: "focus-first-child", groupId: ctx.groupId };
    }
    return { type: "none" };
  }
  if (ctx.key === "ArrowLeft") {
    if (ctx.isGroupHeader && ctx.groupId !== null && ctx.expanded) {
      return { type: "collapse", groupId: ctx.groupId };
    }
    if (ctx.parentGroupId !== null) {
      return { type: "focus-parent", groupId: ctx.parentGroupId };
    }
    return { type: "none" };
  }
  return { type: "none" };
}
