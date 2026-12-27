import assert from "node:assert/strict";
import { after, before, describe, it } from "node:test";
import { createServer } from "vite";
import {
  CargoLog,
  MAX_CRATES_PER_COMMAND,
  filterCargoTimings,
  hasCacheMiss,
  combineCargoTimings,
  externalWork,
  perPackageMisses,
  sortCargoTimings,
  summarizeRunCargoCache,
} from "../src/lib/cargo-log.ts";

const restore =
  "garimpo-clippy> decompressing cargo artifacts from /nix/store/" +
  "gzkf48f5f0h283hbf47jmlllhr765ias-garimpo-deps-0.1.0/target.tar.zst to target\n";
const workspace = "cargo clippy --release --locked --all-targets --workspace -- -D warnings";
const fuzz =
  "cargo clippy --release --locked -p fuzz --features libfuzzer --lib --bins -- -D warnings";
const isolated = (name = "<crate>") =>
  `cargo clippy --release --locked -p ${name} --lib -- -D warnings`;
const finished = "    Finished `release` profile [optimized] target(s) in ";

it("reads successive Garimpo clippy commands across chunks before #258", () => {
  const text =
    restore +
    `garimpo-clippy> +++ command ${workspace}
garimpo-clippy>     Checking keytext v0.1.0 (/build/source/keytext)
garimpo-clippy>    Compiling database_runtime v0.1.0 (/build/source/database_runtime)
garimpo-clippy> ${finished}21.13s
garimpo-clippy> +++ command ${fuzz}
garimpo-clippy>     Checking zeroize v1.9.1
garimpo-clippy>    Compiling serde_json v1.0.157
garimpo-clippy>     Checking fuzz v0.1.0 (/build/source/fuzz)
garimpo-clippy> ${finished}19.74s
`;
  const parser = new CargoLog();
  const timings = [...text].flatMap((char) => parser.append({ stream: "stderr", text: char }));
  assert.deepEqual(timings, [
    {
      derivation: "garimpo-clippy",
      command: workspace,
      seconds: 21.13,
      external: 0,
      restoreId: 1,
      status: "finished",
      crates: [],
    },
    {
      derivation: "garimpo-clippy",
      command: fuzz,
      seconds: 19.74,
      external: 2,
      restoreId: 1,
      status: "finished",
      crates: ["zeroize", "serde_json"],
    },
  ]);
});

it("keeps the per-crate pass separate from fuzz, dependency builds and later restores", () => {
  const text =
    restore +
    `garimpo-clippy> +++ command ${fuzz}
garimpo-clippy>     Checking zeroize v1.9.1
garimpo-clippy> ${finished}19.74s
garimpo-clippy> +++ command ${isolated("garimpo")}
garimpo-clippy>    Compiling serde v1.0.230
garimpo-clippy> ${finished}27.84s
garimpo-checked-deps> +++ command cargo check --release --locked -p artifacts --lib
garimpo-checked-deps>    Compiling serde v1.0.230
garimpo-checked-deps> ${finished}2.85s
garimpo-clippy> +++ command ${isolated("artifacts")}
garimpo-clippy>     Checking zeroize v1.9.1
garimpo-clippy>    Compiling serde v1.0.230
garimpo-clippy> ${finished}2.16s
garimpo-clippy> +++ command ${isolated("keytext")}
garimpo-clippy>     Checking keytext v0.1.0 (/build/source/keytext)
garimpo-clippy> ${finished}0.03s
${restore}garimpo-clippy> +++ command ${isolated("artifacts")}
garimpo-clippy>    Compiling serde v1.0.230
garimpo-clippy> ${finished}2.16s
`;
  const timings = new CargoLog().append({ stream: "stderr", text });
  assert.deepEqual(timings.map(hasCacheMiss), [true, true, false, true, false, true]);
  assert.deepEqual(perPackageMisses(timings), [
    {
      derivation: "garimpo-clippy",
      command: isolated(),
      commands: 3,
      external: 3,
      seconds: 30.03,
    },
  ]);
});

/** @param {string[]} commands */
function restoredCommands(commands) {
  const text =
    restore +
    commands
      .map(
        (command) =>
          `garimpo-clippy> ${command}
garimpo-clippy>     Checking zeroize v1.9.1
garimpo-clippy> ${finished}1s
`,
      )
      .join("");
  return new CargoLog().append({ stream: "stderr", text });
}

it("groups equivalent package selectors and preserves forwarded arguments", () => {
  const timings = restoredCommands([
    "cargo check --package=a",
    "cargo check --package b",
    "cargo check -pc",
    "cargo check -p=d",
    "cargo check -p e@0.1.0",
    "cargo test -p a -- -p shared",
    "cargo test -p b -- -p shared",
  ]);
  assert.equal(timings.length, 7);
  assert.deepEqual(perPackageMisses(timings), [
    {
      derivation: "garimpo-clippy",
      command: "cargo check -p <crate>",
      commands: 5,
      external: 5,
      seconds: 5,
    },
    {
      derivation: "garimpo-clippy",
      command: "cargo test -p <crate> -- -p shared",
      commands: 2,
      external: 2,
      seconds: 2,
    },
  ]);
});

it("keeps ambiguous and multi-package commands out of per-crate subtotals", () => {
  for (const args of [
    "-p {} -p shared",
    "-p {} -pshared",
    "-p {} -qpshared",
    "--package=shared@0.1.0 -p {}",
    "-p {} --workspace",
    "--all -p {}",
    "-p {} --package 'shared-*'",
    `--config 'env.FLAGS=" -p {} --lib"'`,
    `-p {} --config 'env.FLAGS=" -- "' -p shared`,
    "-- -p {}",
    "--\t-p {}",
  ]) {
    const timings = restoredCommands(
      ["a", "b"].map((name) => `cargo test ${args.replace("{}", name)}`),
    );
    assert.deepEqual(timings.map(hasCacheMiss), [true, true], args);
    assert.deepEqual(perPackageMisses(timings), [], args);
  }
});

it("counts Git and registry dependencies in Lune output without assuming a cache", () => {
  const text =
    "   Compiling libghostty-vt-sys v0.2.1 (https://github.com/uzaaft/libghostty-rs?" +
    "rev=cd4d497e8c698b27054a677ce19d1bd1a1a4d8bf#cd4d497e)\n" +
    `   Compiling alsa-sys v0.4.0
   Compiling luned v0.3.0 (/home/lorenzo/Projects/misc/lune/issue-1348/crates/luned)
    Checking lune-domain v0.3.0 (/home/lorenzo/Projects/misc/lune/issue-1348/crates/domain)
    Checking alsa v0.11.0
    Finished ` +
    "`dev` profile [unoptimized + debuginfo] target(s) in 22.22s\n";
  assert.deepEqual(new CargoLog().append({ stream: "stderr", text }), [
    {
      derivation: "",
      command: "cargo",
      seconds: 22.22,
      external: 3,
      restoreId: null,
      status: "finished",
      crates: ["libghostty-vt-sys", "alsa-sys", "alsa"],
    },
  ]);
});

it("separates interleaved dependencies from cache consumers, including split ANSI codes", () => {
  const parser = new CargoLog();
  parser.append({ stream: "stderr", text: restore + "garimpo-clippy> \x1b[3" });
  parser.append({ stream: "stdout", text: "unrelated\n" });
  const text = `2mChecking\x1b[0m zeroize v1.9.1
garimpo-deps> +++ command cargo check --release --locked --workspace --all-targets
garimpo-deps>     Checking cfg-if v1.0.5
garimpo-deps> ${finished}18.10s
garimpo-clippy> ${finished}1.34s\r
`;
  const [deps, check] = parser.append({ stream: "stderr", text });
  assert.equal(deps.external, 1);
  assert.equal(hasCacheMiss(deps), false);
  assert.deepEqual(deps.crates, ["cfg-if"]);
  assert.equal(check.external, 1);
  assert.equal(hasCacheMiss(check), true);
  assert.deepEqual(check.crates, ["zeroize"]);
});

it("ignores malformed and oversized lines, incomplete builds and output past the budget", () => {
  const parser = new CargoLog();
  const text = `cargo check
Checking zeroize v1.9.1
${finished}NaNs
cargo test
${" ".repeat(5000)}Checking zeroize v1.9.1
${finished}1s
Checking cfg-if v1.0.5
`;
  const timings = parser.append({ stream: "stdout", text });
  assert.deepEqual(timings, [
    {
      derivation: "",
      command: "cargo test",
      seconds: 1,
      external: 0,
      restoreId: null,
      status: "finished",
      crates: [],
    },
  ]);
  parser.append({ stream: "stderr", text: "x".repeat(2 ** 21) });
  assert.deepEqual(parser.append({ stream: "stdout", text: finished + "1s\n" }), []);
});

it("limits the number of rendered commands per job", () => {
  const parser = new CargoLog();
  const text = (finished + "0.01s\n").repeat(300);
  assert.equal(parser.append({ stream: "stdout", text }).length, 256);
  assert.deepEqual(parser.append({ stream: "stdout", text }), []);
});

it("starts a new count at restoration and never warns for a dependency derivation", () => {
  const text =
    "garimpo-clippy> Checking old v1.0.0\n" +
    restore +
    `garimpo-clippy> ${finished}2s
garimpo-deps> copying cargo artifacts from /nix/store/previous/target to target
garimpo-deps> Checking dependency v1.0.0
garimpo-deps> ${finished}3s
`;
  const [check, deps] = new CargoLog().append({ stream: "stderr", text });
  assert.equal(check.external, 0);
  assert.equal(hasCacheMiss(check), false);
  assert.equal(deps.external, 1);
  assert.equal(hasCacheMiss(deps), false);
});

it("emits a failed timing on compile error and resets command state", () => {
  const text =
    restore +
    `garimpo-clippy> + cargo check
garimpo-clippy> Checking old v1.0.0
garimpo-clippy> error: could not compile \`old\` (lib) due to 1 previous error
garimpo-clippy> Checking other v2.0.0
garimpo-clippy> ${finished}1s
`;
  const [failed, retry] = new CargoLog().append({ stream: "stderr", text });
  assert.deepEqual(failed, {
    derivation: "garimpo-clippy",
    command: "cargo check",
    seconds: null,
    external: 1,
    restoreId: 1,
    status: "failed",
    crates: ["old"],
  });
  assert.deepEqual(retry, {
    derivation: "garimpo-clippy",
    command: "cargo",
    seconds: 1,
    external: 1,
    restoreId: 1,
    status: "finished",
    crates: ["other"],
  });
  assert.equal(hasCacheMiss(failed), true);
  assert.equal(hasCacheMiss(retry), true);
});

it("exposes live in-progress cache misses and caps stored crate names per command", () => {
  const parser = new CargoLog();
  const manyCrates = Array.from(
    { length: MAX_CRATES_PER_COMMAND + 15 },
    (_, i) => `garimpo-clippy>    Compiling crate-${i} v1.0.0\n`,
  ).join("");
  const emitted = parser.append({
    stream: "stderr",
    text:
      restore +
      `garimpo-clippy> +++ command ${workspace}\n` +
      "garimpo-clippy>    Compiling crate-0 v1.0.0\n" +
      manyCrates,
  });
  assert.deepEqual(emitted, []);

  const active = parser.activeTimings();
  assert.equal(active.length, 1);
  assert.equal(active[0].status, "running");
  assert.equal(active[0].seconds, null);
  assert.equal(hasCacheMiss(active[0]), true);
  assert.equal(active[0].external, MAX_CRATES_PER_COMMAND + 16);
  assert.equal(active[0].crates.length, MAX_CRATES_PER_COMMAND);
  assert.equal(active[0].crates[0], "crate-0");
  assert.equal(active[0].crates[MAX_CRATES_PER_COMMAND - 1], `crate-${MAX_CRATES_PER_COMMAND - 1}`);

  const sample = summarizeRunCargoCache([{ id: "1", name: "clippy" }], { 1: active });
  assert.equal(sample?.crates.length, 8);
  assert.equal(sample?.extraCratesCount, null);
  assert.equal(sample?.totalExternal, MAX_CRATES_PER_COMMAND + 16);

  const completed = parser.append({
    stream: "stderr",
    text: `garimpo-clippy> ${finished}12.5s\n`,
  });
  assert.equal(completed.length, 1);
  assert.equal(completed[0].status, "finished");
  assert.equal(completed[0].crates.length, MAX_CRATES_PER_COMMAND);
  assert.deepEqual(parser.activeTimings(), []);
});

it("summarizes run Cargo cache rebuilds across jobs with deduplication", () => {
  const jobs = [
    { id: "1", name: "nix-eval" },
    { id: "2", name: "clippy" },
    { id: "3", name: "test" },
  ];
  assert.equal(
    summarizeRunCargoCache(jobs, {
      1: [
        {
          derivation: "deps",
          command: "cargo check",
          seconds: 10,
          external: 40,
          restoreId: null,
          status: "finished",
          crates: ["serde"],
        },
      ],
    }),
    null,
  );

  const summary = summarizeRunCargoCache(
    jobs,
    {
      2: [
        {
          derivation: "garimpo-clippy",
          command: "cargo clippy",
          seconds: null,
          external: 3,
          restoreId: 1,
          status: "failed",
          crates: ["zeroize", "serde_json", "tokio"],
        },
      ],
      3: [
        {
          derivation: "garimpo-test",
          command: "cargo nextest run",
          seconds: null,
          external: 2,
          restoreId: 1,
          status: "running",
          crates: ["tokio", "diesel"],
        },
      ],
    },
    3,
  );

  assert.deepEqual(summary, {
    totalExternal: 5,
    jobs: [
      { job: jobs[1], external: 3 },
      { job: jobs[2], external: 2 },
    ],
    crates: ["zeroize", "serde_json", "tokio"],
    extraCratesCount: 1,
  });
});

it("uses the worker command and discards partial lines and cache state across attempts", () => {
  const parser = new CargoLog();
  parser.append({
    stream: "stderr",
    text: "copying cargo artifacts from target to target2\nChecking old v1.0.0\npartial",
  });
  parser.append({ stream: "system", text: "[garimpo-worker] running \`cargo check --locked\`\n" });
  const [retry] = parser.append({ stream: "stderr", text: `Checking new v1.0.0\n${finished}2s\n` });
  assert.equal(retry.command, "cargo check --locked");
  assert.equal(retry.external, 1);
  assert.equal(hasCacheMiss(retry), false);
  assert.equal(retry.status, "finished");
  assert.deepEqual(retry.crates, ["new"]);
});

it("bounds active derivations and frees finished uncached builds", () => {
  const parser = new CargoLog();
  const commands = Array.from({ length: 65 }, (_, index) => `job-${index}> cargo check\n`);
  const text = commands.join("") + `job-64> ${finished}1s\njob-0> ${finished}2s\n`;
  const first = parser.append({ stream: "stderr", text });
  assert.equal(first.length, 1);
  assert.equal(first[0].derivation, "job-0");

  const next = commands[64] + `job-64> ${finished}3s\n`;
  const [last] = parser.append({ stream: "stderr", text: next });
  assert.equal(last.derivation, "job-64");
  assert.equal(last.command, "cargo check");
});

it("keeps evidence without claiming that a terminal or truncated command is running", () => {
  const parser = new CargoLog();
  parser.append({ stream: "stderr", text: restore + "garimpo-clippy> Checking serde v1.0.0\n" });
  const active = parser.activeTimings();
  assert.equal(combineCargoTimings("running", [], active)[0].status, "running");
  for (const state of ["succeeded", "cancelled", "timed_out", "queued", "leased", "failed"]) {
    const [timing] = combineCargoTimings(state, [], active);
    assert.equal(timing.status, "incomplete");
    assert.equal(timing.seconds, null);
    assert.equal(hasCacheMiss(timing), true);
    assert.deepEqual(timing.crates, ["serde"]);
  }
  assert.equal(active[0].status, "running");
  parser.append({ stream: "stderr", text: "x".repeat(2 ** 21) });
  assert.equal(parser.activeTimings()[0].status, "incomplete");
});

it("shares the rendered command budget between live and completed commands", () => {
  const parser = new CargoLog();
  const text = "a> cargo check\nb> cargo build\n" + (finished + "1s\n").repeat(255);
  assert.equal(parser.append({ stream: "stderr", text }).length, 255);
  assert.equal(parser.activeTimings().length, 1);
  assert.equal(parser.append({ stream: "stderr", text: finished + "1s\n" }).length, 1);
  assert.deepEqual(parser.activeTimings(), []);
});

it("counts work, not unique crates, and leaves partial per-package durations unknown", () => {
  const parser = new CargoLog();
  const text =
    restore +
    `garimpo-clippy> ${isolated("one")}
garimpo-clippy> Checking serde v1.0.0
garimpo-clippy> ${finished}2s
garimpo-clippy> ${isolated("two")}
garimpo-clippy> Compiling serde v1.0.0
`;
  const timings = parser.append({ stream: "stderr", text });
  const group = perPackageMisses([...timings, ...parser.activeTimings()])[0];
  assert.equal(group.commands, 2);
  assert.equal(group.seconds, null);
  assert.equal(externalWork(group.external), "2 external crate builds or checks");
  const failed = parser.append({
    stream: "stderr",
    text: "garimpo-clippy> error: could not compile crate\n".repeat(2),
  });
  assert.equal(failed.length, 1);
  assert.equal(failed[0].status, "failed");
  assert.equal(perPackageMisses([...timings, ...failed])[0].seconds, null);
});

it("recognizes untraced local-only failures without warning about the cache", () => {
  const parser = new CargoLog();
  parser.append({
    stream: "stderr",
    text: restore + "garimpo-clippy> Checking local v1.0.0 (/build/source)\n",
  });
  const active = parser.activeTimings();
  assert.equal(active.length, 1);
  assert.equal(hasCacheMiss(active[0]), false);
  const [failed] = parser.append({
    stream: "stderr",
    text: "garimpo-clippy> error: could not compile local\n",
  });
  assert.equal(failed.status, "failed");
  assert.equal(failed.external, 0);
  assert.deepEqual(parser.activeTimings(), []);
  assert.equal(summarizeRunCargoCache([{ id: "1", name: "job" }], { 1: [failed] }), null);
});

it("rejects inconsistent command and crate budgets", () => {
  const parser = new CargoLog();
  const commands = parser.append({ stream: "stdout", text: (finished + "1s\n").repeat(256) });
  assert.throws(() => combineCargoTimings("running", commands, [commands[0]]), /budget/);
  for (const limit of [0, -1, 1.5, Infinity, MAX_CRATES_PER_COMMAND + 1]) {
    assert.throws(() => summarizeRunCargoCache([], {}, limit), /limit/);
  }
});

it("filters and sorts Cargo timings without mutating the input", () => {
  /** @type {import("../src/lib/cargo-log").CargoTiming[]} */
  const timings = [
    {
      derivation: "garimpo-deps",
      command: "cargo check --deps",
      seconds: 30,
      external: 40,
      restoreId: null,
      status: "finished",
      crates: ["serde"],
    },
    {
      derivation: "garimpo-clippy",
      command: "cargo clippy --lib",
      seconds: 8.5,
      external: 2,
      restoreId: 1,
      status: "finished",
      crates: ["serde", "criterion"],
    },
    {
      derivation: "garimpo-test",
      command: "cargo nextest run",
      seconds: null,
      external: 8,
      restoreId: 1,
      status: "failed",
      crates: ["tokio", "reqwest"],
    },
    {
      derivation: "garimpo-clippy",
      command: "cargo clippy --workspace",
      seconds: 15.1,
      external: 0,
      restoreId: 1,
      status: "finished",
      crates: [],
    },
  ];
  const snapshot = timings.map((timing) => timing.command);

  assert.deepEqual(
    filterCargoTimings(timings, false).map((timing) => timing.command),
    snapshot,
  );
  assert.deepEqual(
    filterCargoTimings(timings, true).map((timing) => timing.command),
    ["cargo clippy --lib", "cargo nextest run"],
  );

  assert.deepEqual(
    sortCargoTimings(timings, "original").map((timing) => timing.command),
    snapshot,
  );
  assert.deepEqual(
    sortCargoTimings(timings, "slowest").map((timing) => timing.command),
    ["cargo check --deps", "cargo clippy --workspace", "cargo clippy --lib", "cargo nextest run"],
  );
  assert.deepEqual(
    sortCargoTimings(timings, "rebuilds").map((timing) => timing.command),
    ["cargo nextest run", "cargo clippy --lib", "cargo check --deps", "cargo clippy --workspace"],
  );
  assert.deepEqual(
    timings.map((timing) => timing.command),
    snapshot,
  );
});

it("rejects invalid sort modes, non-finite durations, and oversized Cargo timing lists", () => {
  /** @type {import("../src/lib/cargo-log").CargoTiming} */
  const validTiming = {
    derivation: "garimpo-clippy",
    command: "cargo clippy",
    seconds: 1.5,
    external: 1,
    restoreId: 1,
    status: "finished",
    crates: ["serde"],
  };

  assert.throws(
    () =>
      sortCargoTimings(
        [validTiming],
        /** @type {import("../src/lib/cargo-log").CargoTimingSort} */ ("unknown"),
      ),
    /CargoTimingSort/,
  );

  for (const badSeconds of [Number.NaN, -1, Number.POSITIVE_INFINITY]) {
    assert.throws(
      () => sortCargoTimings([{ ...validTiming, seconds: badSeconds }], "slowest"),
      /CargoTiming\.seconds/,
    );
  }

  for (const badExternal of [-1, 1.5, Number.NaN]) {
    assert.throws(
      () => sortCargoTimings([{ ...validTiming, external: badExternal }], "rebuilds"),
      /CargoTiming\.external/,
    );
  }

  const oversized = Array.from({ length: 257 }, () => validTiming);
  assert.throws(() => filterCargoTimings(oversized, true), /MAX_COMMANDS/);
  assert.throws(() => sortCargoTimings(oversized, "original"), /MAX_COMMANDS/);
});

describe("CargoTimings component SSR", () => {
  /** @type {import("vite").ViteDevServer} */
  let vite;
  /** @type {typeof import("svelte/server").render} */
  let render;
  /** @type {import("svelte").Component<any>} */
  let CargoTimings;

  before(async () => {
    vite = await createServer({
      logLevel: "error",
      server: { middlewareMode: true, hmr: false, ws: false },
      appType: "custom",
    });
    ({ render } = await vite.ssrLoadModule("svelte/server"));
    CargoTimings = (await vite.ssrLoadModule("/src/lib/components/CargoTimings.svelte")).default;
  });

  after(async () => {
    await vite.close();
  });

  it("auto-opens on cache misses with enabled filter and rebuilds sort selected", () => {
    /** @type {import("../src/lib/cargo-log").CargoTiming[]} */
    const timings = [
      {
        derivation: "garimpo-clippy",
        command: "cargo clippy --workspace",
        seconds: 12.4,
        external: 0,
        restoreId: 1,
        status: "finished",
        crates: [],
      },
      {
        derivation: "garimpo-test",
        command: "cargo nextest run --workspace",
        seconds: null,
        external: 8,
        restoreId: 1,
        status: "failed",
        crates: ["serde", "tokio"],
      },
    ];

    const { body } = render(CargoTimings, { props: { timings } });
    assert.match(body, /Possible dependency cache miss/);
    assert.match(body, /<details\b[^>]*\bopen(?:=""|\s|>)/);
    assert.match(body, /Cargo commands \(2\)/);
    assert.match(body, /Cache misses only/);
    const checkbox = body.match(/<input\b[^>]*type="checkbox"[^>]*>/)?.[0];
    assert.ok(checkbox, "expected cache-misses checkbox input");
    assert.doesNotMatch(checkbox, /\sdisabled=""/);
    assert.match(body, /<button\b[^>]*aria-pressed="true"[^>]*>\s*Rebuilds\s*<\/button>/);
    assert.match(body, /<button\b[^>]*aria-pressed="false"[^>]*>\s*Slowest\s*<\/button>/);
    assert.match(body, /<button\b[^>]*aria-pressed="false"[^>]*>\s*Original\s*<\/button>/);
    assert.ok(
      body.indexOf("cargo nextest run --workspace") < body.indexOf("cargo clippy --workspace"),
      "expected cache-miss command to sort ahead of non-miss command in default rebuilds sort",
    );
  });

  it("starts collapsed with disabled cache-miss filter when there are no cache misses", () => {
    /** @type {import("../src/lib/cargo-log").CargoTiming[]} */
    const timings = [
      {
        derivation: "garimpo-clippy",
        command: "cargo clippy --workspace",
        seconds: 12.4,
        external: 0,
        restoreId: 1,
        status: "finished",
        crates: [],
      },
    ];

    const { body } = render(CargoTimings, { props: { timings } });
    assert.doesNotMatch(body, /Possible dependency cache miss/);
    assert.doesNotMatch(body, /<details\b[^>]*\bopen(?:=""|\s|>)/);
    assert.match(body, /Cargo commands \(1\)/);
    const checkbox = body.match(/<input\b[^>]*type="checkbox"[^>]*>/)?.[0];
    assert.ok(checkbox, "expected cache-misses checkbox input");
    assert.match(checkbox, /\sdisabled=""/);
    assert.match(body, /<button\b[^>]*aria-pressed="true"[^>]*>\s*Original\s*<\/button>/);
  });
});
