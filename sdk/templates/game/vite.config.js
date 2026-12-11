import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  // What ships. The rest of assets/ is what it is made from.
  publicDir: "assets/game",
  // Pre-bundling would break the SDK's relative URL to its .wasm file.
  optimizeDeps: { exclude: ["bruin-engine"] },
});
