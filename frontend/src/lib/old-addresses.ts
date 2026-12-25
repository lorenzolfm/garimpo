import {
  CHECKS_HREF,
  inboxHref,
  itemHref,
  parseInboxQuery,
  type InboxQuery,
  type InboxStateName,
  type InboxTrayName,
} from "$lib/inbox";

type Place = { tray: InboxTrayName; state: InboxStateName | null };

const INSIGHT_STAGES: Readonly<Record<string, Place>> = {
  open: { tray: "needs-you", state: "suggested" },
  issue_filed: { tray: "in-flight", state: "filed" },
  tracking: { tray: "in-flight", state: "measuring" },
  improved: { tray: "done", state: "resolved" },
  no_change: { tray: "done", state: "resolved" },
  worse: { tray: "done", state: "resolved" },
};

const FINDING_STATES: Readonly<Record<string, Place>> = {
  suggested: { tray: "needs-you", state: "suggested" },
  held: { tray: "needs-you", state: "held" },
  open: { tray: "in-flight", state: "filed" },
  quiet: { tray: "in-flight", state: "filed" },
  closedCompleted: { tray: "done", state: "closed" },
  closedNotPlanned: { tray: "done", state: "closed" },
  muted: { tray: "done", state: "muted" },
};

function placeIn(places: Readonly<Record<string, Place>>, asked: string | null): Place | null {
  return asked !== null && Object.hasOwn(places, asked) ? places[asked] : null;
}

function inboxWith(change: Partial<InboxQuery>): string {
  return inboxHref(parseInboxQuery(new URLSearchParams()), change);
}

export function insightsAddress(params: URLSearchParams): string {
  const focus = params.get("focus") ?? "";
  if (/^[1-9]\d{0,18}$/.test(focus)) {
    return itemHref({ kind: "insight", id: focus });
  }
  const stage = params.get("stage")?.trim().toLowerCase() ?? null;
  const past: Place | null = params.get("dismissed") === "1" ? { tray: "done", state: null } : null;
  return inboxWith({
    kind: "insight",
    project: params.get("project")?.trim() || null,
    ...(placeIn(INSIGHT_STAGES, stage) ?? past),
  });
}

export function sentinelAddress(params: URLSearchParams): string {
  return inboxWith({ kind: "finding", ...placeIn(FINDING_STATES, params.get("state")) });
}

export const LEARNING_ADDRESS = `${CHECKS_HREF}#learning`;
