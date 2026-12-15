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

export function workerStatusTone(status: WorkerStatusName): string {
  switch (status) {
    case "online":
      return "border-emerald-500/40 bg-emerald-500/10 text-emerald-300";
    case "draining":
      return "border-amber-500/40 bg-amber-500/10 text-amber-300";
    case "revoked":
      return "border-rose-500/40 bg-rose-500/10 text-rose-300";
    case "offline":
    case "unknown":
      return "border-zinc-600 bg-zinc-800 text-zinc-300";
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
