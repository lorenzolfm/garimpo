import { assertInvariant, assertNever } from "$lib/invariant";

const LIST_FOCUS_ITEMS_MAX = 1024;
const DELETE_FOCUS_CANDIDATES_MAX = 4;

export interface DeleteFocusNeighbors {
  readonly deletingId: string;
  readonly nextId: string | null;
  readonly prevId: string | null;
}

export type DeleteFocusOutcome = "deleted" | "retained";

export function captureDeleteFocusNeighbors(
  orderedIds: readonly string[],
  deletingId: string,
): DeleteFocusNeighbors {
  assertInvariant(
    orderedIds.length <= LIST_FOCUS_ITEMS_MAX,
    `orderedIds length ${orderedIds.length} exceeds ${LIST_FOCUS_ITEMS_MAX}`,
  );
  assertInvariant(deletingId.trim().length > 0, "deletingId must be non-empty");

  let deletingIndex = -1;
  for (let index = 0; index < orderedIds.length; index += 1) {
    const itemId = orderedIds[index];
    assertInvariant(itemId.trim().length > 0, `orderedIds[${index}] must be non-empty`);
    if (deletingIndex === -1 && itemId === deletingId) {
      deletingIndex = index;
    }
  }

  const nextId =
    deletingIndex >= 0 && deletingIndex + 1 < orderedIds.length
      ? orderedIds[deletingIndex + 1]
      : null;
  const prevId = deletingIndex > 0 ? orderedIds[deletingIndex - 1] : null;

  assertInvariant(nextId !== deletingId, "nextId must not alias deletingId");
  assertInvariant(prevId !== deletingId, "prevId must not alias deletingId");

  return { deletingId, nextId, prevId };
}

export function deleteFocusCandidateIds(
  neighbors: DeleteFocusNeighbors,
  outcome: DeleteFocusOutcome,
  fallbackId: string | null = null,
): string[] {
  assertInvariant(neighbors.deletingId.trim().length > 0, "neighbors.deletingId must be non-empty");
  if (fallbackId !== null) {
    assertInvariant(fallbackId.trim().length > 0, "fallbackId must be non-empty when provided");
  }

  let rawCandidates: readonly (string | null)[];
  switch (outcome) {
    case "deleted":
      rawCandidates = [neighbors.nextId, neighbors.prevId, fallbackId];
      break;
    case "retained":
      rawCandidates = [neighbors.deletingId, neighbors.nextId, neighbors.prevId, fallbackId];
      break;
    default:
      return assertNever(outcome, "DeleteFocusOutcome");
  }

  const candidates: string[] = [];
  for (let index = 0; index < rawCandidates.length; index += 1) {
    const candidateId = rawCandidates[index];
    if (candidateId === null || candidateId.trim().length === 0) {
      continue;
    }
    if (outcome === "deleted" && candidateId === neighbors.deletingId) {
      continue;
    }
    if (!candidates.includes(candidateId)) {
      candidates.push(candidateId);
    }
  }

  assertInvariant(
    candidates.length <= DELETE_FOCUS_CANDIDATES_MAX,
    `candidate list length ${candidates.length} exceeds ${DELETE_FOCUS_CANDIDATES_MAX}`,
  );
  return candidates;
}
