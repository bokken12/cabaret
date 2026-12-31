import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  build: {
    // A webview's page is written by the extension, which has to know what to load.
    rolldownOptions: { output: { entryFileNames: "ui.js", assetFileNames: "ui[extname]" } },
    // Those of a language or theme are loaded once something is written in it.
    chunkSizeWarningLimit: 1000,
    cssCodeSplit: false,
    modulePreload: false,
  },
});
