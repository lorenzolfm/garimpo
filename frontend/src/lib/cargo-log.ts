import type { LogSegment } from "$lib/run-log";

export type CargoTimingStatus = "running" | "failed" | "finished";

export type CargoTiming = {
  derivation: string;
  command: string;
  seconds: number | null;
  external: number;
  restoreId: number | null;
  status: CargoTimingStatus;
  crates: string[];
};

export type RunCargoCacheJobSummary = {
  jobId: string;
  jobName: string;
  external: number;
  crates: string[];
};

export type RunCargoCacheSummary = {
  totalExternal: number;
  jobs: RunCargoCacheJobSummary[];
  crates: string[];
  extraCratesCount: number;
  firstJobId: string;
  firstJobName: string;
};

type Build = Pick<CargoTiming, "restoreId" | "command" | "external"> & {
  crates: Set<string>;
};

const MAX_CHARS = 2 * 1024 * 1024;
const MAX_LINE = 4096;
const MAX_BUILDS = 64;
const MAX_COMMANDS = 256;
export const MAX_CRATES_PER_COMMAND = 50;
const DEFAULT_RUN_SUMMARY_CRATES_MAX = 8;

const WORKER_COMMAND = /^\[garimpo-worker\] running `(cargo [^`]+)`$/;
const PREFIX = /^([\w.+-]{1,192})>\s*/;
const RESTORE = /^(?:decompressing|copying) cargo artifacts from /;
const COMMAND = /^(?:(?:\++(?: command)?|\$) )?(cargo (?:\+\S+ )?[a-z][\w-]*(?: .*)?)$/;
const CRATE = /^(?:Compiling|Checking) ([\w-]+) v\d+\.\d+\.\d+[\w.+-]*(?: \((.+)\))?$/;
const FINISHED =
  /^Finished `[^`]+` profile \[[^\]]+\] target\(s\) in (?:(\d{1,5})m )?(\d{1,6}(?:\.\d+)?)s$/;

function createBuild(restoreId: number | null, command: string): Build {
  return { restoreId, command, external: 0, crates: new Set<string>() };
}

function recordExternalCrate(build: Build, crateName: string) {
  build.external++;
  if (build.crates.size < MAX_CRATES_PER_COMMAND) {
    build.crates.add(crateName);
  }
}

export function hasCacheMiss(timing: CargoTiming): boolean {
  return timing.restoreId !== null && timing.external > 0;
}

type PackageGroup = {
  derivation: string;
  command: string;
  commands: number;
  external: number;
  seconds: number;
};

const PACKAGE_SELECTION = /\s(?:--(?:workspace|all|package)(?=[=\s]|$)|-[qrv]*p)/g;
const NAMED_PACKAGE = /\s(?:-p(?:=|\s+)?|--package(?:=|\s+))\w[\w-]*(?:[@:][\w.+-]+)?(?=\s|$)/;

function singlePackagePattern(command: string): string | null {
  const args = command.split(/\s--(?:\s|$)/, 1)[0];
  if (/['"\\]/.test(args)) return null;
  if (args.match(PACKAGE_SELECTION)?.length !== 1) return null;
  const selected = NAMED_PACKAGE.exec(args);
  if (!selected) return null;
  return command.replace(selected[0], " -p <crate>");
}

export function perPackageMisses(timings: CargoTiming[]): PackageGroup[] {
  const groups = new Map<string, PackageGroup>();
  for (const timing of timings) {
    if (timing.restoreId === null) continue;
    const pattern = singlePackagePattern(timing.command);
    if (pattern === null) continue;
    const key = `${timing.restoreId}:${pattern}`;
    let group = groups.get(key);
    if (!group) {
      group = {
        derivation: timing.derivation,
        command: pattern,
        commands: 0,
        external: 0,
        seconds: 0,
      };
      groups.set(key, group);
    }
    group.commands++;
    group.external += timing.external;
    group.seconds += timing.seconds ?? 0;
  }
  return [...groups.values()].filter((group) => group.commands > 1 && group.external > 0);
}

export class CargoLog {
  #remaining = MAX_CHARS;
  #completed = 0;
  #restores = 0;
  #tails = new Map<LogSegment["stream"], string>();
  #builds = new Map<string, Build>();

  append({ stream, text }: LogSegment): CargoTiming[] {
    const timings: CargoTiming[] = [];
    if (this.#remaining === 0 || this.#completed === MAX_COMMANDS) {
      return timings;
    }
    const chunk = text.slice(0, this.#remaining);
    this.#remaining -= chunk.length;
    const buffer = (this.#tails.get(stream) ?? "") + chunk;
    let start = 0;
    while (start < buffer.length && this.#completed < MAX_COMMANDS) {
      const end = buffer.indexOf("\n", start);
      if (end === -1) break;
      if (end - start <= MAX_LINE) {
        const timing = this.#line(
          stream,
          buffer
            .slice(start, end)
            .replace(/\x1b\[[0-9;]*m/g, "")
            .trim(),
        );
        if (timing) {
          timings.push(timing);
          this.#completed++;
        }
      }
      start = end + 1;
    }
    this.#tails.set(stream, buffer.slice(start, start + MAX_LINE + 1));
    return timings;
  }

  activeTimings(): CargoTiming[] {
    const active: CargoTiming[] = [];
    for (const [derivation, build] of this.#builds) {
      if (build.external === 0 && build.command === "cargo") {
        continue;
      }
      active.push({
        derivation,
        command: build.command,
        seconds: null,
        external: build.external,
        restoreId: build.restoreId,
        status: "running",
        crates: [...build.crates],
      });
    }
    return active;
  }

  #line(stream: LogSegment["stream"], line: string): CargoTiming | undefined {
    if (stream === "system") {
      if (
        line.startsWith("[garimpo-worker] running `") ||
        line.startsWith("[garimpo-worker] building derivation `") ||
        line.startsWith("[garimpo-worker] fetching ")
      ) {
        this.#builds.clear();
        this.#tails.clear();
        const command = WORKER_COMMAND.exec(line);
        if (command) {
          this.#builds.set("", createBuild(null, command[1]));
        }
      }
      return;
    }

    const prefix = PREFIX.exec(line);
    const derivation = prefix?.[1] ?? "";
    const body = line.slice(prefix?.[0].length ?? 0);
    if (body.startsWith("cargoArtifacts not set") || body === "Running phase: unpackPhase") {
      this.#builds.delete(derivation);
      return;
    }
    const build = this.#builds.get(derivation);
    if (!build && this.#builds.size >= MAX_BUILDS) return;

    if (RESTORE.test(body)) {
      const restoreId = /(?:^|-)deps(?:-|$)/.test(derivation) ? null : ++this.#restores;
      this.#builds.set(derivation, createBuild(restoreId, "cargo"));
      return;
    }

    const restoreId = build?.restoreId ?? null;
    const command = COMMAND.exec(body);
    if (command) {
      this.#builds.set(derivation, createBuild(restoreId, command[1]));
      return;
    }

    const crate = CRATE.exec(body);
    if (crate) {
      if (!crate[2] || /^(?:https?|ssh|git):\/\//.test(crate[2])) {
        const target = build ?? createBuild(restoreId, "cargo");
        if (!build) {
          this.#builds.set(derivation, target);
        }
        recordExternalCrate(target, crate[1]);
      }
      return;
    }

    const finished = FINISHED.exec(body);
    const failed = !finished && body.startsWith("error: could not compile ");
    if (!finished && !failed) return;

    const external = build?.external ?? 0;
    const commandName = build?.command ?? "cargo";
    const crates = build ? [...build.crates] : [];

    if (restoreId !== null) {
      this.#builds.set(derivation, createBuild(restoreId, "cargo"));
    } else {
      this.#builds.delete(derivation);
    }

    return {
      derivation,
      command: commandName,
      seconds: finished ? Number(finished[1] ?? 0) * 60 + Number(finished[2]) : null,
      external,
      restoreId,
      status: finished ? "finished" : "failed",
      crates,
    };
  }
}

export function summarizeRunCargoCache(
  jobs: ReadonlyArray<{ id: string; name: string }>,
  timingsByJob: Readonly<Record<string, readonly CargoTiming[] | undefined>>,
  maxCrates: number = DEFAULT_RUN_SUMMARY_CRATES_MAX,
): RunCargoCacheSummary | null {
  const affectedJobs: RunCargoCacheJobSummary[] = [];
  const uniqueCrates: string[] = [];
  const seenCrates = new Set<string>();
  let totalExternal = 0;

  for (const job of jobs) {
    const jobTimings = timingsByJob[job.id];
    if (!jobTimings || jobTimings.length === 0) {
      continue;
    }
    let jobExternal = 0;
    const jobCrates: string[] = [];
    const jobSeen = new Set<string>();
    for (const timing of jobTimings) {
      if (!hasCacheMiss(timing)) {
        continue;
      }
      jobExternal += timing.external;
      for (const crate of timing.crates ?? []) {
        if (!jobSeen.has(crate)) {
          jobSeen.add(crate);
          jobCrates.push(crate);
        }
        if (!seenCrates.has(crate)) {
          seenCrates.add(crate);
          uniqueCrates.push(crate);
        }
      }
    }
    if (jobExternal > 0) {
      totalExternal += jobExternal;
      affectedJobs.push({
        jobId: job.id,
        jobName: job.name,
        external: jobExternal,
        crates: jobCrates,
      });
    }
  }

  if (affectedJobs.length === 0) {
    return null;
  }

  const limit = Math.max(1, maxCrates);
  const crates = uniqueCrates.slice(0, limit);
  const extraCratesCount = Math.max(0, uniqueCrates.length - crates.length);

  return {
    totalExternal,
    jobs: affectedJobs,
    crates,
    extraCratesCount,
    firstJobId: affectedJobs[0].jobId,
    firstJobName: affectedJobs[0].jobName,
  };
}
