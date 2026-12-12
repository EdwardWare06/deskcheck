import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// This config runs in Node; the app's tsconfig has no Node types.
declare const process: { env: Record<string, string | undefined> };

// Tauri serves the dev build from a fixed port (see src-tauri/tauri.conf.json).
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: {
    target: "es2022",
    // Source maps only in debug builds (`tauri build --debug` sets this);
    // they would add ~14 MB to the installed app.
    sourcemap: Boolean(process.env.TAURI_ENV_DEBUG),
    chunkSizeWarningLimit: 4096,
  },
  worker: { format: "es" },
});
