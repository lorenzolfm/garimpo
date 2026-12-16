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

const PREFIX = /^([\w.+-]{1,192})>\s*/;
const RESTORE = /^(?:decompressing|copying) cargo artifacts from /;
const COMMAND = /^(?:(?:\++(?: command)?|\$) )?(cargo (?:\+\S+ )?[a-z][\w-]*(?: .*)?)$/;
const CRATE = /^(?:Compiling|Checking) [\w-]+ v\d+\.\d+\.\d+[\w.+-]*(?: \((.+)\))?$/;
const FINISHED =
  /^Finished `[^`]+` profile \[[^\]]+\] target\(s\) in (?:(\d{1,5})m )?(\d{1,6}(?:\.\d+)?)s$/;

export class CargoLog {
  #remaining = MAX_CHARS;
  #completed = 0;
  #tails = new Map<string, string>();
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
    while (this.#completed < MAX_COMMANDS) {
      const end = buffer.indexOf("\n", start);
      if (end === -1) break;
      if (end - start <= MAX_LINE) {
        const timing = this.#line(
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

  #line(line: string): CargoTiming | undefined {
    const prefix = PREFIX.exec(line);
    const derivation = prefix?.[1] ?? "";
    const body = line.slice(prefix?.[0].length ?? 0);
    if (body.startsWith("cargoArtifacts not set") || body === "Running phase: unpackPhase") {
      this.#builds.delete(derivation);
      return;
    }
    const restore = RESTORE.test(body);
    const command = COMMAND.exec(body);
    const crate = CRATE.exec(body);
    const finished = FINISHED.exec(body);
    if (!restore && !command && !crate && !finished) return;

    let build = this.#builds.get(derivation);
    if (!build) {
      if (this.#builds.size >= MAX_BUILDS) return;
      build = { restored: false, command: "", external: 0 };
      this.#builds.set(derivation, build);
    }
    if (restore) {
      build.restored = !/(?:^|-)deps(?:-|$)/.test(derivation);
    } else if (command) {
      build.command = command[1];
      build.external = 0;
    } else if (crate) {
      if (!crate[1] || /^(?:https?|ssh|git):\/\//.test(crate[1])) build.external++;
    } else if (finished) {
      const timing = {
        derivation,
        command: build.command || "cargo",
        seconds: Number(finished[1] ?? 0) * 60 + Number(finished[2]),
        external: build.external,
        rebuilt: build.restored && build.external > 0,
      };
      build.command = "";
      build.external = 0;
      return timing;
    }
  }
}
