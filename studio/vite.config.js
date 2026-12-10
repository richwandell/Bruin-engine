import { defineConfig } from "vite";

export default defineConfig({
  // Pre-bundling would break the SDK's relative URL to its .wasm file.
  optimizeDeps: { exclude: ["bruin-engine"] },
});
