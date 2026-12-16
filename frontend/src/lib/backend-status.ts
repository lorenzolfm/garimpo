import type { StatusTone } from "$lib/components/ui";

export type BackendErrorReason = "unreachable" | "timeout" | "configuration" | "invalid_response";

export interface BackendErrorDetail {
  readonly label: string;
  readonly guidance: string;
}

export const BACKEND_ERROR_DETAILS: Readonly<Record<BackendErrorReason, BackendErrorDetail>> = {
  configuration: {
    label: "Backend configuration error",
    guidance:
      "The server cannot connect to the control plane due to a configuration issue. " +
      "Check the server configuration, then try again.",
  },
  timeout: {
    label: "Connection timed out",
    guidance: "The control plane did not respond in time. Try again or inspect server logs.",
  },
  invalid_response: {
    label: "Invalid backend response",
    guidance:
      "The control plane returned an empty or invalid response. Inspect server logs, then retry.",
  },
  unreachable: {
    label: "Control plane unreachable",
    guidance:
      "Could not reach the gRPC backend. Verify the control plane service is running, then retry.",
  },
};

export interface BackendConnectedStatus {
  readonly state: "connected";
  readonly checkedAt: string;
}

export interface BackendErrorStatus {
  readonly state: "error";
  readonly reasonCode: BackendErrorReason;
  readonly label: string;
  readonly guidance: string;
  readonly checkedAt: string;
}

export type BackendStatus = BackendConnectedStatus | BackendErrorStatus;

export function makeBackendConnectedStatus(): BackendConnectedStatus {
  return {
    state: "connected",
    checkedAt: new Date().toISOString(),
  };
}

export function makeBackendErrorStatus(reasonCode: BackendErrorReason): BackendErrorStatus {
  const detail = BACKEND_ERROR_DETAILS[reasonCode];
  if (detail === undefined) {
    throw new Error(`Invariant violation: unknown BackendErrorReason ${String(reasonCode)}`);
  }
  return {
    state: "error",
    reasonCode,
    label: detail.label,
    guidance: detail.guidance,
    checkedAt: new Date().toISOString(),
  };
}

export interface OverviewBadge {
  readonly tone: StatusTone;
  readonly label: string;
}

export type OverviewState =
  | {
      readonly kind: "checking";
      readonly badge: OverviewBadge;
    }
  | {
      readonly kind: "connected";
      readonly checking: boolean;
      readonly badge: OverviewBadge;
    }
  | {
      readonly kind: "error";
      readonly checking: boolean;
      readonly status: BackendErrorStatus;
      readonly badge: OverviewBadge;
    };

export function deriveOverviewState(
  status: BackendStatus | undefined,
  checking: boolean,
): OverviewState {
  if (status === undefined) {
    return {
      kind: "checking",
      badge: { tone: "neutral", label: "Checking control plane…" },
    };
  }
  if (status.state === "connected") {
    return {
      kind: "connected",
      checking,
      badge: checking
        ? { tone: "neutral", label: "Checking control plane…" }
        : { tone: "ok", label: "Control plane connected" },
    };
  }
  return {
    kind: "error",
    checking,
    status,
    badge: checking
      ? { tone: "neutral", label: "Checking control plane…" }
      : { tone: "error", label: status.label },
  };
}

export function formatCheckedAt(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) {
    return "—";
  }
  return parsed.toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
  });
}
