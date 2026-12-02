import { defineConfig } from "vite";

// Fixed port + no HMR websocket to a remote host: dev server is localhost only.
export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
  build: { target: "es2022", outDir: "dist", assetsInlineLimit: 0 },
});
