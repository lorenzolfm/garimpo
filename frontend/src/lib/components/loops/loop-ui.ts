import type { TabListItem } from "$lib/components/ui";
import {
  TOKENS_PER_WEEK_MAX,
  TOKENS_PER_WEEK_MIN,
  TOUR_PAGES_MAX,
  formatTokens,
  isTourUrl,
  type BoardColumnId,
  type SuggestionView,
  type TourPageView,
  type boardOf,
} from "$lib/loops";

export type BoardColumn = ReturnType<typeof boardOf>[number];
export type SuggestionTab = "all" | BoardColumnId;

export interface TourRow {
  id: number;
  url: string;
  label: string;
}

export function buildSuggestionTabs(board: readonly BoardColumn[]): TabListItem<SuggestionTab>[] {
  const total = board.reduce((sum, column) => sum + column.suggestions.length, 0);
  return [
    { id: "all", label: `All ${total}` },
    ...board.map((column) => ({
      id: column.id,
      label: `${column.label} ${column.suggestions.length}`,
    })),
  ];
}

export function defaultSuggestionTab(board: readonly BoardColumn[]): SuggestionTab {
  return board.find((column) => column.suggestions.length > 0)?.id ?? "all";
}

export function visibleSuggestionsForTab(
  board: readonly BoardColumn[],
  tab: SuggestionTab,
): { suggestions: SuggestionView[]; emptyMessage: string } {
  if (tab === "all") {
    return {
      suggestions: board.flatMap((column) => column.suggestions),
      emptyMessage: "No suggestions yet",
    };
  }
  const column = board.find((candidate) => candidate.id === tab);
  if (column === undefined) {
    throw new Error(`Invariant violation: the board has no column ${tab}`);
  }
  return { suggestions: column.suggestions, emptyMessage: column.empty };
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
      const url = row.url.trim().replaceAll("|", "%7C");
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
  const typed = url.trim();
  const isStillTypingScheme = "https://".startsWith(typed);
  if (isStillTypingScheme || isTourUrl(typed)) {
    return null;
  }
  return typed.startsWith("https://")
    ? "Enter a valid https:// address."
    : "Must start with https://";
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

export function tokenBudgetHelper(tokens: number | null | undefined): string {
  if (
    typeof tokens === "number" &&
    tokens >= TOKENS_PER_WEEK_MIN &&
    tokens <= TOKENS_PER_WEEK_MAX
  ) {
    return `${formatTokens(tokens)} tokens/week`;
  }
  return `${formatTokens(TOKENS_PER_WEEK_MIN)}–${formatTokens(TOKENS_PER_WEEK_MAX)} tokens/week`;
}
