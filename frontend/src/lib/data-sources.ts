import type { StatusTone } from "$lib/components/ui";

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
