import type { LogSegment } from "$lib/run-log";
import { assertInvariant, assertNever } from "./invariant.ts";

export type CargoTiming = {
  derivation: string;
  command: string;
  external: number;
  restoreId: number | null;
  crates: string[];
} & (
  | { status: "finished"; seconds: number }
  | { status: "running" | "failed" | "incomplete"; seconds: null }
);

type CacheJob = { id: string; name: string };

type RunCargoCacheSummary<Job extends CacheJob> = {
  totalExternal: number;
  jobs: { job: Job; external: number }[];
  crates: string[];
  extraCratesCount: number | null;
};

type Build = Pick<CargoTiming, "restoreId" | "external"> & {
  command: string | null;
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

function createBuild(restoreId: number | null, command: string | null): Build {
  return { restoreId, command, external: 0, crates: new Set<string>() };
}

function recordExternalCrate(build: Build, crateName: string) {
  build.external++;
  if (build.crates.size < MAX_CRATES_PER_COMMAND) {
    build.crates.add(crateName);
  }
}

export type CargoTimingSort = "rebuilds" | "slowest" | "original";

export function hasCacheMiss(timing: CargoTiming): boolean {
  return timing.restoreId !== null && timing.external > 0;
}

function assertCargoTimingsBudget(timings: readonly CargoTiming[]): void {
  assertInvariant(
    timings.length <= MAX_COMMANDS,
    `Cargo timings count ${timings.length} exceeds MAX_COMMANDS (${MAX_COMMANDS})`,
  );
}

function assertValidTimingMetrics(timing: CargoTiming): void {
  assertInvariant(
    Number.isInteger(timing.external) && timing.external >= 0,
    `CargoTiming.external must be a non-negative integer, got ${timing.external}`,
  );
  if (timing.seconds !== null) {
    assertInvariant(
      Number.isFinite(timing.seconds) && timing.seconds >= 0,
      `CargoTiming.seconds must be finite and non-negative, got ${timing.seconds}`,
    );
  }
}

export function filterCargoTimings(
  timings: readonly CargoTiming[],
  cacheMissesOnly: boolean,
): CargoTiming[] {
  assertCargoTimingsBudget(timings);
  assertInvariant(typeof cacheMissesOnly === "boolean", "cacheMissesOnly must be a boolean");
  const filtered = cacheMissesOnly ? timings.filter(hasCacheMiss) : [...timings];
  assertInvariant(
    filtered.length <= timings.length,
    "filtered Cargo timings cannot exceed input length",
  );
  if (!cacheMissesOnly) {
    assertInvariant(
      filtered.length === timings.length,
      "unfiltered Cargo timings must preserve input length",
    );
  }
  return filtered;
}

function compareSecondsDesc(a: number | null, b: number | null): number {
  if (a !== null) {
    assertInvariant(Number.isFinite(a) && a >= 0, `invalid duration ${a}`);
  }
  if (b !== null) {
    assertInvariant(Number.isFinite(b) && b >= 0, `invalid duration ${b}`);
  }
  if (a === b) return 0;
  if (a === null) return 1;
  if (b === null) return -1;
  return b - a;
}

export function sortCargoTimings(
  timings: readonly CargoTiming[],
  sort: CargoTimingSort,
): CargoTiming[] {
  assertCargoTimingsBudget(timings);
  for (const timing of timings) {
    assertValidTimingMetrics(timing);
  }
  const copy = [...timings];
  let sorted: CargoTiming[];
  switch (sort) {
    case "original":
      sorted = copy;
      break;
    case "slowest":
      sorted = copy.sort((a, b) => compareSecondsDesc(a.seconds, b.seconds));
      break;
    case "rebuilds":
      sorted = copy.sort((a, b) => {
        const missDiff = Number(hasCacheMiss(b)) - Number(hasCacheMiss(a));
        if (missDiff !== 0) return missDiff;
        const externalDiff = b.external - a.external;
        if (externalDiff !== 0) return externalDiff;
        return compareSecondsDesc(a.seconds, b.seconds);
      });
      break;
    default:
      return assertNever(sort, "CargoTimingSort");
  }
  assertInvariant(
    sorted.length === timings.length,
    "sorted Cargo timings must preserve input length",
  );
  return sorted;
}

type PackageGroup = {
  derivation: string;
  command: string;
  commands: number;
  external: number;
  seconds: number | null;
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
    if (timing.seconds === null) {
      group.seconds = null;
    } else if (group.seconds !== null) {
      group.seconds += timing.seconds;
    }
  }
  return [...groups.values()].filter((group) => group.commands > 1 && group.external > 0);
}

export class CargoLog {
  #remaining = MAX_CHARS;
  #completed = 0;
  #restores = 0;
  #tails = new Map<LogSegment["stream"], string>();
  #builds = new Map<string, Build>();
  #active: readonly CargoTiming[] | undefined;

  append({ stream, text }: LogSegment): CargoTiming[] {
    const timings: CargoTiming[] = [];
    if (this.#remaining === 0 || this.#completed === MAX_COMMANDS) {
      return timings;
    }
    const chunk = text.slice(0, this.#remaining);
    this.#remaining -= chunk.length;
    if (this.#remaining === 0) this.#active = undefined;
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

  activeTimings(): readonly CargoTiming[] {
    if (this.#active) return this.#active;
    const active: CargoTiming[] = [];
    for (const [derivation, build] of this.#builds) {
      if (this.#completed + active.length >= MAX_COMMANDS) break;
      if (build.command === null) {
        continue;
      }
      active.push({
        derivation,
        command: build.command,
        seconds: null,
        external: build.external,
        restoreId: build.restoreId,
        status: this.#remaining === 0 ? "incomplete" : "running",
        crates: [...build.crates],
      });
    }
    this.#active = active;
    return active;
  }

  #setBuild(derivation: string, build: Build | null) {
    this.#active = undefined;
    if (build === null) this.#builds.delete(derivation);
    else this.#builds.set(derivation, build);
  }

  #line(stream: LogSegment["stream"], line: string): CargoTiming | undefined {
    if (stream === "system") {
      if (
        line.startsWith("[garimpo-worker] running `") ||
        line.startsWith("[garimpo-worker] building derivation `") ||
        line.startsWith("[garimpo-worker] fetching ")
      ) {
        this.#active = undefined;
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
      this.#setBuild(derivation, null);
      return;
    }
    const build = this.#builds.get(derivation);
    if (!build && this.#builds.size >= MAX_BUILDS) return;

    if (RESTORE.test(body)) {
      const restoreId = /(?:^|-)deps(?:-|$)/.test(derivation) ? null : ++this.#restores;
      this.#setBuild(derivation, createBuild(restoreId, null));
      return;
    }

    const restoreId = build?.restoreId ?? null;
    const command = COMMAND.exec(body);
    if (command) {
      this.#setBuild(derivation, createBuild(restoreId, command[1]));
      return;
    }

    const crate = CRATE.exec(body);
    if (crate) {
      const external = !crate[2] || /^(?:https?|ssh|git):\/\//.test(crate[2]);
      if (!external && build?.command) return;
      const target = build ?? createBuild(restoreId, "cargo");
      target.command ??= "cargo";
      if (external) recordExternalCrate(target, crate[1]);
      this.#setBuild(derivation, target);
      return;
    }

    const finished = FINISHED.exec(body);
    const failed = !finished && body.startsWith("error: could not compile ");
    if (!finished && !failed) return;

    if (failed && !build?.command) return;

    const external = build?.external ?? 0;
    const commandName = build?.command ?? "cargo";
    const crates = build ? [...build.crates] : [];

    this.#setBuild(derivation, restoreId === null ? null : createBuild(restoreId, null));

    const timing = { derivation, command: commandName, external, restoreId, crates };
    if (!finished) return { ...timing, status: "failed", seconds: null };
    const seconds = Number(finished[1] ?? 0) * 60 + Number(finished[2]);
    return { ...timing, status: "finished", seconds };
  }
}

export function combineCargoTimings(
  state: string,
  commands: CargoTiming[],
  active: readonly CargoTiming[],
): CargoTiming[] {
  if (commands.length + active.length > MAX_COMMANDS) {
    throw new Error("Invariant violation: Cargo timings exceed the per-job command budget");
  }
  if (active.length === 0) return commands;
  if (state === "running" || state === "stopping") return [...commands, ...active];
  return [
    ...commands,
    ...active.map((timing): CargoTiming => ({
      ...timing,
      status: "incomplete",
      seconds: null,
    })),
  ];
}

export function externalWork(count: number): string {
  return count === 1
    ? "1 external crate build or check"
    : `${count} external crate builds or checks`;
}

export function addCrateNames(names: Set<string>, timing: CargoTiming) {
  if (names.size === MAX_CRATES_PER_COMMAND) return;
  for (const crate of timing.crates) {
    names.add(crate);
    if (names.size === MAX_CRATES_PER_COMMAND) break;
  }
}

export function summarizeRunCargoCache<Job extends CacheJob>(
  jobs: readonly Job[],
  timingsByJob: Readonly<Record<string, readonly CargoTiming[] | undefined>>,
  maxCrates: number = DEFAULT_RUN_SUMMARY_CRATES_MAX,
): RunCargoCacheSummary<Job> | null {
  if (!Number.isInteger(maxCrates) || maxCrates < 1 || maxCrates > MAX_CRATES_PER_COMMAND) {
    throw new Error("Invariant violation: invalid Cargo summary crate limit");
  }
  const affectedJobs: RunCargoCacheSummary<Job>["jobs"] = [];
  const names = new Set<string>();
  let totalExternal = 0;

  for (const job of jobs) {
    let external = 0;
    for (const timing of timingsByJob[job.id] ?? []) {
      if (!hasCacheMiss(timing)) continue;
      external += timing.external;
      addCrateNames(names, timing);
    }
    if (external > 0) {
      totalExternal += external;
      affectedJobs.push({ job, external });
    }
  }

  if (affectedJobs.length === 0) return null;
  const crates = [...names].slice(0, maxCrates);
  return {
    totalExternal,
    jobs: affectedJobs,
    crates,
    extraCratesCount: names.size === MAX_CRATES_PER_COMMAND ? null : names.size - crates.length,
  };
}
