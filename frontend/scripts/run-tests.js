import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { availableParallelism } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const CONCURRENCY_MAX = 8;

const UNSIGNED_INTEGER_PATTERN = /^[0-9]+$/;

/**
 * Resolve bounded test concurrency from NIX_BUILD_CORES or detected CPU parallelism.
 * Treats unset, empty, or "0" (Nix auto-cores) as auto-detect; rejects malformed values.
 *
 * @param {string | undefined} rawNixCores
 * @param {number} detectedParallelism
 * @returns {number}
 */
export function resolveConcurrency(rawNixCores, detectedParallelism) {
  assert.ok(Number.isInteger(CONCURRENCY_MAX), "CONCURRENCY_MAX must be an integer");
  assert.ok(CONCURRENCY_MAX >= 1, "CONCURRENCY_MAX must be positive");
  assert.ok(
    Number.isInteger(detectedParallelism) && detectedParallelism >= 1,
    `detectedParallelism must be a positive integer, got: ${String(detectedParallelism)}`,
  );

  let requested = detectedParallelism;
  if (rawNixCores !== undefined && rawNixCores !== "") {
    if (!UNSIGNED_INTEGER_PATTERN.test(rawNixCores)) {
      throw new RangeError(
        `NIX_BUILD_CORES must be a non-negative integer, got: ${JSON.stringify(rawNixCores)}`,
      );
    }
    const parsed = Number(rawNixCores);
    if (!Number.isSafeInteger(parsed)) {
      throw new RangeError(
        `NIX_BUILD_CORES exceeds safe integer range: ${JSON.stringify(rawNixCores)}`,
      );
    }
    if (parsed > 0) {
      requested = parsed;
    }
  }

  const concurrency = Math.max(1, Math.min(requested, CONCURRENCY_MAX));
  assert.ok(Number.isInteger(concurrency), "resolved concurrency must be an integer");
  assert.ok(concurrency >= 1, "resolved concurrency must be >= 1");
  assert.ok(concurrency <= CONCURRENCY_MAX, "resolved concurrency must be <= CONCURRENCY_MAX");
  return concurrency;
}

/**
 * Build Node test runner arguments, preserving an explicit caller --test-concurrency flag.
 *
 * @param {readonly string[]} extraArgs
 * @param {number} concurrency
 * @returns {string[]}
 */
export function buildNodeTestArgs(extraArgs, concurrency) {
  assert.ok(Array.isArray(extraArgs), "extraArgs must be an array");
  assert.ok(
    Number.isInteger(concurrency) && concurrency >= 1 && concurrency <= CONCURRENCY_MAX,
    `concurrency must be in [1, ${CONCURRENCY_MAX}], got: ${String(concurrency)}`,
  );

  let hasExplicitConcurrency = false;
  for (const arg of extraArgs) {
    if (arg === "--") {
      break;
    }
    if (arg === "--test-concurrency" || arg.startsWith("--test-concurrency=")) {
      hasExplicitConcurrency = true;
      break;
    }
  }

  const args = hasExplicitConcurrency
    ? ["--test", ...extraArgs]
    : ["--test", `--test-concurrency=${concurrency}`, ...extraArgs];
  assert.equal(args[0], "--test", "first argument must enable node --test");
  return args;
}

function runMain() {
  const concurrency = resolveConcurrency(process.env.NIX_BUILD_CORES, availableParallelism());
  const args = buildNodeTestArgs(process.argv.slice(2), concurrency);
  const child = spawn(process.execPath, args, { stdio: "inherit" });

  /** @param {NodeJS.Signals} signal */
  const forwardSignal = (signal) => {
    if (child.exitCode === null && child.signalCode === null) {
      child.kill(signal);
    }
  };
  /** @type {readonly NodeJS.Signals[]} */
  const forwardedSignals = ["SIGINT", "SIGTERM"];
  for (const signal of forwardedSignals) {
    process.on(signal, forwardSignal);
  }

  const detachSignalHandlers = () => {
    for (const signal of forwardedSignals) {
      process.off(signal, forwardSignal);
    }
  };

  child.on("exit", (code, signal) => {
    detachSignalHandlers();
    if (signal) {
      process.kill(process.pid, signal);
      return;
    }
    process.exit(code ?? 1);
  });

  child.on("error", (error) => {
    detachSignalHandlers();
    console.error(error);
    process.exit(1);
  });
}

const isEntrypoint =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isEntrypoint) {
  runMain();
}
