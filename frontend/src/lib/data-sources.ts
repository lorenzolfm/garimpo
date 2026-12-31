import type { StatusTone } from "$lib/components/ui/StatusBadge.svelte";
import { assertInvariant, assertNever } from "$lib/invariant";

export const DATA_SOURCES_MAX = 16;
export const DATA_SOURCE_TOKEN_BYTES_MAX = 1024;

export type FeedTypeName = "prometheus" | "loki" | "tempo";
export type CheckOutcomeName =
  "healthy" | "unreachable" | "redirected" | "not-grafana" | "token-refused" | "no-usable-feed";
export type TokenAccessName = "viewer" | "elevated" | "unknown";

export interface DataSourceFeedView {
  publicId: string;
  uid: string;
  name: string;
  type: FeedTypeName;
  missingSince: string | null;
}

export interface DataSourceView {
  publicId: string;
  name: string;
  baseUrl: string;
  enabled: boolean;
  tokenAccess: TokenAccessName;
  lastCheckedAt: string | null;
  lastCheckOutcome: CheckOutcomeName;
  feeds: DataSourceFeedView[];
}

export interface ConnectFormValues {
  name: string;
  baseUrl: string;
  transport: string;
}

export type DataSourcePanelKind = "edit" | "disconnect";
export type DataSourcePanel = { kind: "none" } | { kind: DataSourcePanelKind; publicId: string };
export type DataSourceProblemTarget = { kind: DataSourcePanelKind; publicId: string };

function assertPanelTarget(kind: DataSourcePanelKind, publicId: string): void {
  assertInvariant(
    kind === "edit" || kind === "disconnect",
    `unknown DataSourcePanelKind ${String(kind)}`,
  );
  assertInvariant(publicId.length > 0, "data source publicId must be non-empty");
}

export function panelContainerId(kind: DataSourcePanelKind, publicId: string): string {
  assertPanelTarget(kind, publicId);
  return `${kind}-${publicId}`;
}

export function panelTriggerId(kind: DataSourcePanelKind, publicId: string): string {
  assertPanelTarget(kind, publicId);
  return `${kind}-trigger-${publicId}`;
}

export function panelFocusTargetId(kind: DataSourcePanelKind, publicId: string): string {
  assertPanelTarget(kind, publicId);
  switch (kind) {
    case "edit":
      return `name-${publicId}`;
    case "disconnect":
      return `disconnect-confirm-${publicId}`;
    default:
      return assertNever(kind, "DataSourcePanelKind");
  }
}

export function isProblemShownInline(params: {
  problem: string | null;
  target: DataSourceProblemTarget | null;
  panel: DataSourcePanel;
  sourcePublicIds: readonly string[];
}): boolean {
  const { problem, target, panel, sourcePublicIds } = params;
  if (target !== null) {
    assertPanelTarget(target.kind, target.publicId);
  }
  if (panel.kind !== "none") {
    assertPanelTarget(panel.kind, panel.publicId);
  }
  if (problem === null || target === null || panel.kind === "none") {
    return false;
  }
  if (panel.kind !== target.kind || panel.publicId !== target.publicId) {
    return false;
  }
  return sourcePublicIds.includes(target.publicId);
}

export function shouldClosePanelOnEscape(params: {
  panel: DataSourcePanel;
  pending: string | null;
  key: string;
  isComposing: boolean;
  defaultPrevented: boolean;
  focusInsideCard: boolean;
}): boolean {
  const { panel, pending, key, isComposing, defaultPrevented, focusInsideCard } = params;
  if (panel.kind === "none") {
    return false;
  }
  assertPanelTarget(panel.kind, panel.publicId);
  if (pending !== null || key !== "Escape" || isComposing || defaultPrevented) {
    return false;
  }
  return focusInsideCard;
}

export const FEED_TYPE_LABELS: Readonly<Record<FeedTypeName, string>> = {
  prometheus: "Prometheus",
  loki: "Loki",
  tempo: "Tempo",
};

export const CHECK_OUTCOMES: Readonly<
  Record<CheckOutcomeName, { label: string; tone: StatusTone; advice: string | null }>
> = {
  healthy: { label: "Healthy", tone: "ok", advice: null },
  unreachable: {
    label: "Unreachable",
    tone: "error",
    advice: "garimpo got no usable answer. Check that Grafana is up and reachable from garimpo.",
  },
  redirected: {
    label: "Redirected",
    tone: "error",
    advice: "Grafana now redirects. garimpo never follows, so connect the URL it redirects to.",
  },
  "not-grafana": {
    label: "Not Grafana",
    tone: "error",
    advice: "Something other than Grafana answers at this URL.",
  },
  "token-refused": {
    label: "Token refused",
    tone: "error",
    advice: "The token expired or was revoked. Replace it.",
  },
  "no-usable-feed": {
    label: "No usable feed",
    tone: "warning",
    advice: "The token sees no Loki, Prometheus or Tempo datasource.",
  },
};

const NAME_PATTERN = /^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$/;
const TOKEN_PATTERN = /^[\x21-\x7e]+$/;

export function isValidDataSourceName(value: string): boolean {
  return NAME_PATTERN.test(value);
}

export function isValidDataSourceToken(value: string): boolean {
  return value.length <= DATA_SOURCE_TOKEN_BYTES_MAX && TOKEN_PATTERN.test(value);
}

export function baseUrlProblem(value: string, allowPlainHttp: boolean): string | null {
  const url = URL.parse(value);
  if (!url || (url.protocol !== "https:" && url.protocol !== "http:")) {
    return "Enter Grafana's full URL, for example https://grafana.example.com.";
  }
  if (url.username || url.password || url.search || url.hash) {
    return "The URL can't hold a user, a password, a query or a fragment.";
  }
  if (url.protocol === "http:" && !allowPlainHttp) {
    return "Use https, or choose plain http for a private or in-cluster host.";
  }
  return null;
}
