import type { LogSegment } from "$lib/run-log";

export type CargoTiming = {
  derivation: string;
  command: string;
  seconds: number;
  external: number;
  rebuilt: boolean;
};

type Build = {
  restored: boolean;
  command: string;
  external: number;
};

const MAX_CHARS = 2 * 1024 * 1024;
const MAX_LINE = 4096;
const MAX_BUILDS = 64;
const MAX_COMMANDS = 256;

const WORKER_COMMAND = /^\[garimpo-worker\] running `(cargo [^`]+)`$/;
const PREFIX = /^([\w.+-]{1,192})>\s*/;
const RESTORE = /^(?:decompressing|copying) cargo artifacts from /;
const COMMAND = /^(?:(?:\++(?: command)?|\$) )?(cargo (?:\+\S+ )?[a-z][\w-]*(?: .*)?)$/;
const CRATE = /^(?:Compiling|Checking) [\w-]+ v\d+\.\d+\.\d+[\w.+-]*(?: \((.+)\))?$/;
const FINISHED =
  /^Finished `[^`]+` profile \[[^\]]+\] target\(s\) in (?:(\d{1,5})m )?(\d{1,6}(?:\.\d+)?)s$/;

export class CargoLog {
  #remaining = MAX_CHARS;
  #completed = 0;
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
          this.#builds.set("", { restored: false, command: command[1], external: 0 });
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
      const restored = !/(?:^|-)deps(?:-|$)/.test(derivation);
      this.#builds.set(derivation, { restored, command: "cargo", external: 0 });
      return;
    }

    const restored = build?.restored ?? false;
    const command = COMMAND.exec(body);
    if (command) {
      this.#builds.set(derivation, { restored, command: command[1], external: 0 });
      return;
    }

    const crate = CRATE.exec(body);
    if (crate) {
      if (!crate[1] || /^(?:https?|ssh|git):\/\//.test(crate[1])) {
        if (build) build.external++;
        else this.#builds.set(derivation, { restored, command: "cargo", external: 1 });
      }
      return;
    }

    const finished = FINISHED.exec(body);
    if (!finished && !body.startsWith("error: could not compile ")) return;

    if (restored) {
      this.#builds.set(derivation, { restored, command: "cargo", external: 0 });
    } else {
      this.#builds.delete(derivation);
    }
    if (!finished) return;

    const external = build?.external ?? 0;
    return {
      derivation,
      command: build?.command ?? "cargo",
      seconds: Number(finished[1] ?? 0) * 60 + Number(finished[2]),
      external,
      rebuilt: restored && external > 0,
    };
  }
}
