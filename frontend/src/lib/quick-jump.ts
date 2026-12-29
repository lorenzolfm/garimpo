export type QuickJumpCategory =
  "section" | "loop" | "suggestion" | "finding" | "insight" | "run" | "project";

export interface QuickJumpItem {
  id: string;
  category: QuickJumpCategory;
  label: string;
  subtitle: string | null;
  href: string;
  badge: string;
  shortcut?: string;
}

export interface QuickJumpResponse {
  query: string;
  items: QuickJumpItem[];
}

export const QUICK_JUMP_DEBOUNCE_MS = 180;
export const QUICK_JUMP_QUERY_MAX_LENGTH = 120;
export const QUICK_JUMP_CATEGORY_CAP = 5;

const NUMERIC_ID_PATTERN = /^#?([1-9]\d{0,18})$/;

export function parseNumericQuickJumpQuery(query: string): string | null {
  const match = NUMERIC_ID_PATTERN.exec(query.trim());
  return match ? match[1] : null;
}

export function quickJumpMatchesText(
  query: string,
  ...haystacks: (string | null | undefined)[]
): boolean {
  const trimmed = query.trim().toLowerCase();
  if (!trimmed) {
    return true;
  }
  const tokens = trimmed.split(/\s+/).filter(Boolean);
  const combined = haystacks
    .filter((part): part is string => typeof part === "string" && part.length > 0)
    .join(" ")
    .toLowerCase();
  return tokens.every((token) => combined.includes(token));
}

export function quickJumpCategoryLabel(category: QuickJumpCategory): string {
  switch (category) {
    case "section":
      return "Section";
    case "loop":
      return "Loop";
    case "suggestion":
      return "Suggestion";
    case "finding":
      return "Finding";
    case "insight":
      return "Insight";
    case "run":
      return "Run";
    case "project":
      return "Project";
  }
}

export function formatUnifiedQuickJumpCount(
  total: number,
  query: string,
  loading: boolean,
): string {
  if (loading && query.trim().length > 0) {
    return total > 0 ? `${total} results (searching…)` : "Searching…";
  }
  if (total === 0) {
    return "No results";
  }
  return total === 1 ? "1 result" : `${total} results`;
}
