import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// @tauri-apps/cli sets TAURI_DEV_HOST when running on a mobile/remote target.
const host = process.env.TAURI_DEV_HOST;
const rawDevPort = process.env.PROMPTHUB_DEV_PORT?.trim();
const parsedDevPort = rawDevPort && /^\d+$/.test(rawDevPort) ? Number.parseInt(rawDevPort, 10) : NaN;
const devPort =
  Number.isInteger(parsedDevPort) && parsedDevPort >= 1 && parsedDevPort <= 65535
    ? parsedDevPort
    : 5173;
const hmrPort = devPort < 65535 ? devPort + 1 : devPort - 1;

// https://vitejs.dev/config/
export default defineConfig({
  plugins: [react()],

  // Tauri expects Vite to bind the exact port configured in devUrl (strictPort: true).
  // On Windows with Hyper-V / WinNAT, excluded TCP port ranges shift across reboots
  // within 1024-15000 (which can block 5173 with EACCES). `scripts/dev-runner.mjs`
  // probes 5173 first and passes an available fallback port via PROMPTHUB_DEV_PORT
  // and `tauri dev --config` when needed.
  clearScreen: false,
  server: {
    port: devPort,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: hmrPort,
        }
      : undefined,
    watch: {
      // Don't watch the Rust backend or the read-only reference tree.
      ignored: ["**/src-tauri/**", "**/ref/**"],
    },
  },
  build: {
    rollupOptions: {
      output: {
        // Keep the entry under Rollup's 500 kB warning. Locales already load
        // via dynamic import(); vendor libraries stay in their own files.
        manualChunks(id) {
          if (!id.includes("node_modules")) {
            return undefined;
          }
          if (id.includes("lucide-react")) {
            return "icons";
          }
          if (id.includes("i18next")) {
            return "i18n";
          }
          // Match the package directory so `react` does not catch `react-dom`.
          if (/[/\\](?:react-dom|scheduler|react)[/\\]/.test(id)) {
            return "react-vendor";
          }
          return undefined;
        },
      },
    },
  },
});
