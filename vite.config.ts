import { defineConfig } from "vite";
import { resolve } from "path";

export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: {
    target: "es2022",
    rollupOptions: {
      input: {
        main: resolve(import.meta.dirname, "index.html"),
        panel: resolve(import.meta.dirname, "panel.html"),
        pin: resolve(import.meta.dirname, "pin.html"),
        studio: resolve(import.meta.dirname, "studio.html"),
        welcome: resolve(import.meta.dirname, "welcome.html"),
        fx: resolve(import.meta.dirname, "fx.html"),
        organize: resolve(import.meta.dirname, "organize.html"),
      },
    },
  },
});
