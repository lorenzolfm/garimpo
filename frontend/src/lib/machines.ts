import type { StatusTone } from "$lib/components/ui";

export type WorkerStatusName = "online" | "offline" | "draining" | "revoked" | "unknown";

export type WorkerView = {
  id: string;
  name: string;
  status: WorkerStatusName;
  os: string;
  arch: string;
  cpuCores: number;
  memoryMib: number;
  diskFreeMib: string;
  capabilities: string[];
  labels: string[];
  maxConcurrency: number;
  paused: boolean;
  acceptingWork: boolean;
  lastHeartbeatAt: string | null;
  revokedAt: string | null;
};

export function workerStatusTone(status: WorkerStatusName): StatusTone {
  switch (status) {
    case "online":
      return "ok";
    case "draining":
      return "warning";
    case "revoked":
      return "error";
    case "offline":
    case "unknown":
      return "neutral";
  }
}

export function formatMib(mib: number | string): string {
  if (typeof mib === "string" && mib.trim().length === 0) {
    return "—";
  }
  const value = typeof mib === "string" ? Number(mib) : mib;
  if (!Number.isFinite(value) || value < 0) {
    return "—";
  }
  if (value >= 1024) {
    return `${(value / 1024).toFixed(1)} GiB`;
  }
  return `${value} MiB`;
}
