import type { LoopCardView, LoopHealthName, LoopKindName, LoopsHomeView } from "$lib/loops-home";
import {
  InboxKind,
  LoopHealth,
  LoopKind,
  type ListLoopsResponse,
  type LoopCard,
} from "$lib/proto/garimpo/v1/loops";
import { authMetadata, InvalidResponseError, loops, unary } from "./grpc";
import { rowView } from "./inbox";
import { timestampToIso } from "./proto";

function loopKindName(kind: LoopKind): LoopKindName {
  switch (kind) {
    case LoopKind.RELIABILITY:
      return "builtin-reliability";
    case LoopKind.CI_SPEED:
      return "builtin-ci-speed";
    case LoopKind.CUSTOM:
      return "custom";
    default:
      throw new InvalidResponseError(`Unknown loop kind ${kind}`);
  }
}

function missingKindLabel(kind: InboxKind): string {
  switch (kind) {
    case InboxKind.FINDING:
      return "Sentinel findings";
    case InboxKind.INSIGHT:
      return "CI insights";
    case InboxKind.SUGGESTION:
      return "Loop suggestions";
    default:
      return "Unknown source";
  }
}

function loopHealthName(health: LoopHealth): LoopHealthName {
  switch (health) {
    case LoopHealth.CRITICAL:
      return "critical";
    case LoopHealth.ATTENTION:
      return "attention";
    case LoopHealth.HEALTHY:
      return "healthy";
    default:
      throw new InvalidResponseError(`Unknown loop health ${health}`);
  }
}

function loopCardView(card: LoopCard): LoopCardView {
  return {
    id: card.id,
    projectSlug: card.projectSlug,
    name: card.name,
    kind: loopKindName(card.kind),
    health: loopHealthName(card.health),
    newByDay: card.newByDay,
    counts: {
      needsYou: card.counts?.needsYou ?? 0,
      inFlight: card.counts?.inFlight ?? 0,
      snoozed: card.counts?.snoozed ?? 0,
      done: card.counts?.done ?? 0,
    },
    topItems: card.topItems.map(rowView),
    paused: card.paused,
    lastActivityAt: timestampToIso(card.lastActivityAt),
    createdAt: timestampToIso(card.createdAt),
    loopPublicId: card.loopPublicId || null,
  };
}

export async function listLoopsHome(
  token: string,
  project?: string | null,
): Promise<LoopsHomeView> {
  const client = loops();
  const response: ListLoopsResponse = await unary(
    client,
    client.listLoops,
    { projectSlug: project ?? undefined },
    { metadata: authMetadata(token) },
  );
  return {
    loops: response.loops.map(loopCardView),
    projectSlugs: response.projectSlugs,
    missing: response.missing.map(missingKindLabel),
    isCut: response.isCut,
    sentinelPaused: response.sentinelPaused,
  };
}
