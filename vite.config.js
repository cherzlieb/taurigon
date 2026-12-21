import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [
    // Tailwind v4 läuft als Vite-Plugin (ersetzt PostCSS + autoprefixer).
    tailwindcss(),
    sveltekit({
      adapter: adapter({
        pages: "build",
        assets: "build",
        fallback: "index.html",
        precompress: false,
        strict: true,
      }),
      preprocess: vitePreprocess(),
    }),
  ],

  // Tauri erwartet einen festen Dev-Port (siehe tauri.conf.json -> devUrl).
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? { protocol: "ws", host, port: 1421  }
      : undefined,
    watch: {
      // src-tauri wird von Cargo überwacht, nicht von Vite.
      ignored: ["**/src-tauri/**"],
    },
  },
});
