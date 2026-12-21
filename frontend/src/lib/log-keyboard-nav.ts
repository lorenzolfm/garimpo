export interface RovingNavKeyOptions {
  readonly visibleKeys: ReadonlySet<string>;
  readonly focusedKey: string | null;
  readonly preferredKeys: readonly string[];
}

export function resolveRovingNavKey(options: RovingNavKeyOptions): string | null {
  const { visibleKeys, focusedKey, preferredKeys } = options;
  if (focusedKey !== null && visibleKeys.has(focusedKey)) {
    return focusedKey;
  }
  for (const key of preferredKeys) {
    if (visibleKeys.has(key)) {
      return key;
    }
  }
  return visibleKeys.values().next().value ?? null;
}

type LogNavRow<T> =
  | { kind: "line" }
  | { kind: "collapsed"; groupId: string }
  | { kind: "expanded"; groupId: string; firstChild: T | null };

type HorizontalLogNavAction<T> =
  | { type: "none" }
  | { type: "expand" | "collapse"; groupId: string }
  | { type: "focus"; target: T };

export function resolveHorizontalLogNav<T extends object>(
  key: "ArrowLeft" | "ArrowRight",
  row: LogNavRow<T>,
  parent: T | null,
): HorizontalLogNavAction<T> {
  if (key === "ArrowRight") {
    if (row.kind === "collapsed") {
      return { type: "expand", groupId: row.groupId };
    }
    if (row.kind === "expanded" && row.firstChild !== null) {
      return { type: "focus", target: row.firstChild };
    }
    return { type: "none" };
  }
  if (row.kind === "expanded") {
    return { type: "collapse", groupId: row.groupId };
  }
  return parent === null ? { type: "none" } : { type: "focus", target: parent };
}
