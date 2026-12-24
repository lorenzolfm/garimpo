import type { TabListItem } from "$lib/components/ui";
import {
  TOKENS_PER_WEEK_MAX,
  TOKENS_PER_WEEK_MIN,
  TOUR_PAGES_MAX,
  formatTokens,
  type SuggestionView,
  type TourPageView,
  type boardOf,
} from "$lib/loops";

export type BoardColumn = ReturnType<typeof boardOf>[number];

export interface TourRow {
  id: number;
  url: string;
  label: string;
}

export function buildSuggestionTabs(
  board: readonly BoardColumn[],
  totalCount: number,
): TabListItem<string>[] {
  return [
    { id: "all", label: `All ${totalCount}` },
    ...board.map((column) => ({
      id: column.id,
      label: `${column.label} ${column.suggestions.length}`,
    })),
  ];
}

export function defaultSuggestionTab(board: readonly BoardColumn[]): string {
  const firstNonEmpty = board.find((column) => column.suggestions.length > 0);
  return firstNonEmpty ? firstNonEmpty.id : "all";
}

export function visibleSuggestionsForTab(
  board: readonly BoardColumn[],
  activeTab: string,
): { suggestions: SuggestionView[]; emptyMessage: string } {
  if (activeTab === "all") {
    return {
      suggestions: board.flatMap((column) => column.suggestions),
      emptyMessage: "",
    };
  }
  const match = board.find((column) => column.id === activeTab);
  if (!match) {
    return {
      suggestions: board.flatMap((column) => column.suggestions),
      emptyMessage: "",
    };
  }
  return {
    suggestions: match.suggestions,
    emptyMessage: match.empty,
  };
}

export function tourRowsFrom(
  tour: readonly TourPageView[],
  isCompetitor: boolean,
  requireAtLeastOne: boolean,
  startId = 1,
): TourRow[] {
  const rows = tour
    .filter((page) => page.isCompetitor === isCompetitor)
    .map((page, index) => ({
      id: startId + index,
      url: page.url,
      label: page.label,
    }));
  if (rows.length === 0 && requireAtLeastOne) {
    return [{ id: startId, url: "", label: "" }];
  }
  return rows;
}

export function serializeTourRows(rows: readonly Pick<TourRow, "url" | "label">[]): string {
  return rows
    .map((row) => {
      const url = row.url.trim();
      const label = row.label.trim();
      if (url === "" && label === "") {
        return "";
      }
      return label === "" ? url : `${url} | ${label}`;
    })
    .filter((line) => line !== "")
    .join("\n");
}

export function tourRowUrlError(url: string): string | null {
  const trimmed = url.trim();
  if (trimmed === "") {
    return null;
  }
  if (!trimmed.startsWith("https://")) {
    return "Must start with https://";
  }
  if (/\s/.test(trimmed) || !URL.canParse(trimmed)) {
    return "Enter a valid https:// address.";
  }
  return null;
}

export function countConfiguredTourRows(
  ownRows: readonly Pick<TourRow, "url">[],
  competitorRows: readonly Pick<TourRow, "url">[],
): number {
  let count = 0;
  for (const row of ownRows) {
    if (row.url.trim() !== "") {
      count += 1;
    }
  }
  for (const row of competitorRows) {
    if (row.url.trim() !== "") {
      count += 1;
    }
  }
  return count;
}

export function canAddTourRow(
  ownRows: readonly unknown[],
  competitorRows: readonly unknown[],
): boolean {
  return ownRows.length + competitorRows.length < TOUR_PAGES_MAX;
}

export function tokenBudgetHelper(value: number | string | null | undefined): string {
  const parsed = typeof value === "number" ? value : Number(value);
  if (Number.isFinite(parsed) && parsed > 0) {
    return `${formatTokens(parsed)} tokens/week`;
  }
  return `${formatTokens(TOKENS_PER_WEEK_MIN)}–${formatTokens(TOKENS_PER_WEEK_MAX)} tokens/week`;
}
