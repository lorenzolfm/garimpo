import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import adapter from "@sveltejs/adapter-node";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { createServer } from "vite";

const FRONTEND_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const ALLOWED_OPTION_KEYS = new Set([
  "appType",
  "logLevel",
  "plugins",
  "resolve",
  "root",
  "ssr",
  "wsServer",
]);

/** @type {Set<string>} */
const activeScratchDirs = new Set();
let exitCleanupRegistered = false;

/**
 * Remove a scratch directory created by createTestViteServer.
 *
 * @param {string} scratchDir
 */
function removeScratchDir(scratchDir) {
  assert.ok(path.isAbsolute(scratchDir), "scratchDir must be an absolute path");
  assert.ok(
    path.basename(scratchDir).startsWith("garimpo-vite-test-"),
    `refusing to remove unexpected scratchDir: ${scratchDir}`,
  );
  rmSync(scratchDir, { recursive: true, force: true, maxRetries: 3 });
}

function cleanupAllScratchDirs() {
  for (const scratchDir of activeScratchDirs) {
    activeScratchDirs.delete(scratchDir);
    try {
      removeScratchDir(scratchDir);
    } catch (error) {
      console.error(`failed to remove Vite test scratch dir ${scratchDir}:`, error);
    }
  }
}

function ensureExitCleanupRegistered() {
  if (exitCleanupRegistered) {
    return;
  }
  exitCleanupRegistered = true;
  process.once("exit", cleanupAllScratchDirs);
}

/**
 * @typedef {{
 *   root?: string;
 *   appType?: import("vite").AppType;
 *   logLevel?: import("vite").LogLevel;
 *   resolve?: import("vite").InlineConfig["resolve"];
 *   ssr?: import("vite").InlineConfig["ssr"];
 *   plugins?: import("vite").InlineConfig["plugins"];
 *   wsServer?: import("node:http").Server;
 * }} TestViteServerOptions
 */

/**
 * Validate caller options at runtime so parallel-isolation settings cannot be bypassed.
 *
 * @param {unknown} overrides
 * @returns {TestViteServerOptions}
 */
function validateOptions(overrides) {
  assert.ok(
    overrides !== null && typeof overrides === "object" && !Array.isArray(overrides),
    "createTestViteServer options must be a plain object",
  );
  for (const key of Object.keys(overrides)) {
    assert.ok(
      ALLOWED_OPTION_KEYS.has(key),
      `createTestViteServer does not allow option "${key}" (isolation settings are fixed)`,
    );
  }
  const options = /** @type {TestViteServerOptions} */ (overrides);
  if (options.wsServer !== undefined) {
    assert.equal(
      typeof options.wsServer.on,
      "function",
      "createTestViteServer wsServer must be an HTTP server instance",
    );
  }
  return options;
}

/**
 * Create a Vite SSR dev server isolated from other parallel test workers.
 * Each server gets its own Vite cacheDir and SvelteKit outDir under
 * node_modules/.cache (so Node ESM resolution finds node_modules/@sveltejs/kit
 * and Prettier/git ignore it) while preserving pre-synced tsconfig rootDirs so
 * .svelte-kit/ and node_modules/$app/tsconfig.json are never rewritten concurrently.
 *
 * @param {TestViteServerOptions} [overrides]
 */
export async function createTestViteServer(overrides = {}) {
  const options = validateOptions(overrides);
  const root = path.resolve(options.root ?? FRONTEND_ROOT);
  assert.ok(path.isAbsolute(root), `expected absolute root path, got: ${root}`);
  assert.ok(
    existsSync(path.join(root, "package.json")),
    `createTestViteServer root must contain package.json: ${root}`,
  );

  const cacheParent = path.join(root, "node_modules", ".cache");
  mkdirSync(cacheParent, { recursive: true });
  const scratchDir = mkdtempSync(path.join(cacheParent, "garimpo-vite-test-"));
  const relativeScratch = path.relative(cacheParent, scratchDir);
  assert.ok(
    relativeScratch.length > 0 &&
      !relativeScratch.startsWith("..") &&
      !path.isAbsolute(relativeScratch),
    `scratchDir must reside inside cacheParent: ${scratchDir}`,
  );

  const outDir = path.join(scratchDir, "svelte-kit");
  const cacheDir = path.join(scratchDir, "vite-cache");
  activeScratchDirs.add(scratchDir);
  ensureExitCleanupRegistered();

  let cleaned = false;
  const cleanup = () => {
    if (cleaned) {
      return;
    }
    cleaned = true;
    activeScratchDirs.delete(scratchDir);
    removeScratchDir(scratchDir);
  };

  const plugins = options.plugins ?? [
    sveltekit({
      adapter: adapter(),
      alias: { $lib: "src/lib" },
      outDir,
      preprocess: vitePreprocess(),
      typescript: {
        config(config) {
          config.compilerOptions = {
            ...config.compilerOptions,
            rootDirs: ["../..", "../../.svelte-kit/types"],
          };
          return config;
        },
      },
    }),
    tailwindcss(),
  ];

  try {
    const server = await createServer({
      root,
      configFile: false,
      logLevel: options.logLevel ?? "error",
      cacheDir,
      plugins,
      ...(options.appType !== undefined ? { appType: options.appType } : {}),
      ...(options.resolve !== undefined ? { resolve: options.resolve } : {}),
      ...(options.ssr !== undefined ? { ssr: options.ssr } : {}),
      server: {
        middlewareMode: true,
        hmr: false,
        ws: options.wsServer !== undefined ? { server: options.wsServer } : false,
      },
    });

    const originalClose = server.close.bind(server);
    server.close = async () => {
      try {
        await originalClose();
      } finally {
        cleanup();
      }
    };

    return server;
  } catch (error) {
    cleanup();
    throw error;
  }
}
