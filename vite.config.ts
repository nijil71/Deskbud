import { defineConfig } from "vite";
import { resolve } from "path";

export default defineConfig({
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: {
    target: "es2022",
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        panel: resolve(__dirname, "panel.html"),
        pin: resolve(__dirname, "pin.html"),
        studio: resolve(__dirname, "studio.html"),
        welcome: resolve(__dirname, "welcome.html"),
        fx: resolve(__dirname, "fx.html"),
        organize: resolve(__dirname, "organize.html"),
      },
    },
  },
});
