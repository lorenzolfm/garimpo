import adapter from "@sveltejs/adapter-node";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

// The first browsers with light-dark(). An older target makes the build rewrite it in a way that
// stops `always-dark` from working below the root.
const CSS_TARGET = ["chrome123", "edge123", "firefox120", "safari17.5"];

export default defineConfig({
  build: { cssTarget: CSS_TARGET },
  plugins: [
    sveltekit({
      adapter: adapter(),
      alias: { $lib: "src/lib" },
      preprocess: vitePreprocess(),
    }),
    tailwindcss(),
  ],
});
