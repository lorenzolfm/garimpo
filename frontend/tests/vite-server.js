import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import path from "node:path";
import adapter from "@sveltejs/adapter-node";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { createServer } from "vite";

/**
 * Create a Vite SSR dev server isolated from other parallel test workers.
 * Each server gets its own Vite cacheDir and SvelteKit outDir under
 * node_modules/.cache (so Node ESM resolution finds node_modules/@sveltejs/kit
 * and Prettier/git ignore it) while preserving pre-synced tsconfig rootDirs so
 * .svelte-kit/ and node_modules/$app/tsconfig.json are never rewritten concurrently.
 *
 * @param {import("vite").InlineConfig} [overrides]
 */
export async function createTestViteServer(overrides = {}) {
  const root = path.resolve(overrides.root ?? process.cwd());
  const cacheParent = path.join(root, "node_modules", ".cache");
  mkdirSync(cacheParent, { recursive: true });
  const scratchDir = mkdtempSync(path.join(cacheParent, "garimpo-vite-test-"));
  const outDir = path.join(scratchDir, "svelte-kit");
  const cacheDir = path.join(scratchDir, "vite-cache");
  let cleaned = false;

  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    process.off("exit", cleanup);
    rmSync(scratchDir, { recursive: true, force: true });
  };
  process.once("exit", cleanup);

  try {
    const server = await createServer({
      configFile: false,
      logLevel: "error",
      cacheDir,
      plugins: [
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
      ],
      ...overrides,
      server: {
        middlewareMode: true,
        ...overrides.server,
        hmr: false,
        ws: false,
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
