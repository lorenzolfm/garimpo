import { spawn } from "node:child_process";
import { availableParallelism } from "node:os";

const MAX_CONCURRENCY = 8;

/**
 * Resolve bounded test concurrency from NIX_BUILD_CORES (when positive) or CPU count.
 */
function resolveConcurrency() {
  const fromNix = Number.parseInt(process.env.NIX_BUILD_CORES ?? "", 10);
  const detected = Number.isInteger(fromNix) && fromNix > 0 ? fromNix : availableParallelism();
  return Math.max(1, Math.min(detected, MAX_CONCURRENCY));
}

const concurrency = resolveConcurrency();
const args = ["--test", `--test-concurrency=${concurrency}`, ...process.argv.slice(2)];
const child = spawn(process.execPath, args, { stdio: "inherit" });

child.on("exit", (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 1);
});

child.on("error", (error) => {
  console.error(error);
  process.exit(1);
});
