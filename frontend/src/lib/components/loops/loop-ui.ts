import type { TabListItem } from "$lib/components/ui/TabList.svelte";
import { assertInvariant, assertNever } from "$lib/invariant";
import {
  LOOP_READS,
  TOKENS_PER_WEEK_MAX,
  TOKENS_PER_WEEK_MIN,
  TOUR_PAGES_MAX,
  formatTokens,
  isTourUrl,
  type BoardColumnId,
  type LoopReadName,
  type SuggestionView,
  type TourPageView,
  type boardOf,
} from "$lib/loops";

export type BoardColumn = ReturnType<typeof boardOf>[number];
export type SuggestionTab = "all" | BoardColumnId;
export type TourSection = "own" | "competitor";

export interface TourRow {
  id: number;
  url: string;
  label: string;
}

export type TourFocusTarget =
  { kind: "row"; section: TourSection; rowId: number } | { kind: "add"; section: TourSection };

export interface TourRowsUpdate {
  ownRows: TourRow[];
  competitorRows: TourRow[];
  focus: TourFocusTarget;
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

function assertPositiveRowId(rowId: number, name: string) {
  assertInvariant(Number.isSafeInteger(rowId), `${name} must be a safe integer`);
  assertInvariant(rowId >= 1, `${name} must be positive`);
}

export function readsSelectionFrom(
  selected: readonly LoopReadName[],
): Record<LoopReadName, boolean> {
  const selection: Record<LoopReadName, boolean> = {
    runs: false,
    job_logs: false,
    tests: false,
    signals: false,
    insights: false,
  };
  assertInvariant(
    Object.keys(selection).length === LOOP_READS.length,
    "reads selection must cover every LOOP_READS entry",
  );
  for (const id of selected) {
    assertInvariant(id in selection, `unknown loop read ${id}`);
    selection[id] = true;
  }
  return selection;
}

export function tourUrlInputId(prefix: string, section: TourSection, rowId: number): string {
  assertInvariant(prefix.length > 0, "tour input prefix must be non-empty");
  assertPositiveRowId(rowId, "rowId");
  switch (section) {
    case "own":
      return `${prefix}-own-url-${rowId}`;
    case "competitor":
      return `${prefix}-comp-url-${rowId}`;
    default:
      assertNever(section, "TourSection");
  }
}

export function addTourRowTo(
  ownRows: readonly TourRow[],
  competitorRows: readonly TourRow[],
  section: TourSection,
  nextRowId: number,
): TourRowsUpdate | null {
  assertPositiveRowId(nextRowId, "nextRowId");
  const isDuplicateId =
    ownRows.some((row) => row.id === nextRowId) ||
    competitorRows.some((row) => row.id === nextRowId);
  assertInvariant(!isDuplicateId, `duplicate tour row id ${nextRowId}`);
  if (!canAddTourRow(ownRows, competitorRows)) {
    return null;
  }
  const row: TourRow = { id: nextRowId, url: "", label: "" };
  let nextOwn: TourRow[];
  let nextCompetitors: TourRow[];
  switch (section) {
    case "own":
      nextOwn = [...ownRows, row];
      nextCompetitors = [...competitorRows];
      break;
    case "competitor":
      nextOwn = [...ownRows];
      nextCompetitors = [...competitorRows, row];
      break;
    default:
      assertNever(section, "TourSection");
  }
  assertInvariant(
    nextOwn.length + nextCompetitors.length <= TOUR_PAGES_MAX,
    "tour row count must not exceed TOUR_PAGES_MAX",
  );
  return {
    ownRows: nextOwn,
    competitorRows: nextCompetitors,
    focus: { kind: "row", section, rowId: row.id },
  };
}

export function removeTourRowFrom(
  ownRows: readonly TourRow[],
  competitorRows: readonly TourRow[],
  section: TourSection,
  rowId: number,
  required: boolean,
): TourRowsUpdate | null {
  assertPositiveRowId(rowId, "rowId");
  let rows: readonly TourRow[];
  let otherRows: readonly TourRow[];
  let otherSection: TourSection;
  switch (section) {
    case "own":
      rows = ownRows;
      otherRows = competitorRows;
      otherSection = "competitor";
      break;
    case "competitor":
      rows = competitorRows;
      otherRows = ownRows;
      otherSection = "own";
      break;
    default:
      assertNever(section, "TourSection");
  }
  const removedIndex = rows.findIndex((row) => row.id === rowId);
  if (removedIndex < 0) {
    return null;
  }
  const clearedRequired = required && rows.length === 1;
  const nextRows = clearedRequired
    ? rows.map((row) => (row.id === rowId ? { ...row, url: "", label: "" } : row))
    : rows.filter((row) => row.id !== rowId);
  const nextOwn = section === "own" ? nextRows : [...ownRows];
  const nextCompetitors = section === "competitor" ? nextRows : [...competitorRows];
  let focus: TourFocusTarget;
  if (clearedRequired) {
    focus = { kind: "row", section, rowId };
  } else if (nextRows.length > 0) {
    const focusIndex = Math.min(removedIndex, nextRows.length - 1);
    assertInvariant(focusIndex >= 0, "focus row index must be non-negative");
    assertInvariant(focusIndex < nextRows.length, "focus row index must be in bounds");
    focus = { kind: "row", section, rowId: nextRows[focusIndex].id };
  } else {
    assertInvariant(!required, "required tour section must not become empty");
    if (canAddTourRow(nextOwn, nextCompetitors)) {
      focus = { kind: "add", section };
    } else {
      assertInvariant(
        otherRows.length > 0,
        "other tour section must have a row when add buttons remain disabled",
      );
      focus = { kind: "row", section: otherSection, rowId: otherRows[0].id };
    }
  }
  return { ownRows: nextOwn, competitorRows: nextCompetitors, focus };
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
