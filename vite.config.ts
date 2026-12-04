import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

// Our JSX goes through src/i18n, which translates text when another language is chosen.
const i18n = (file: string) => fileURLToPath(new URL(`./src/i18n/${file}`, import.meta.url));

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [react({ jsxImportSource: "orbital-jsx" })],
  resolve: {
    alias: [
      { find: /^orbital-jsx\/jsx-runtime$/, replacement: i18n("jsx-runtime.ts") },
      { find: /^orbital-jsx\/jsx-dev-runtime$/, replacement: i18n("jsx-dev-runtime.ts") },
      { find: /^orbital-jsx$/, replacement: i18n("jsx-runtime.ts") },
    ],
  },
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/crates/**"] } },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: "safari15", // WKWebView on macOS 12+
    minify: !process.env.TAURI_ENV_DEBUG ? "esbuild" : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    chunkSizeWarningLimit: 6000,
    rollupOptions: {
      output: {
        // Pages load on demand, which would make every shared icon a file of its own.
        // (Not experimentalMinChunkSize: it merges editor languages into what every launch loads.)
        manualChunks: (id) => (id.includes("/node_modules/lucide-react/") ? "icons" : undefined),
      },
    },
  },
  test: { environment: "node", include: ["src/**/*.test.ts", "scripts/**/*.test.mjs"] },
});
