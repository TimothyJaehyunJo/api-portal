import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  preview: {
    port: 5173,
    host: "0.0.0.0",
  },
  server: {
    port: 5173,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:8800",
        changeOrigin: true,
      },
      "/gateway": {
        target: "http://127.0.0.1:8800",
        changeOrigin: true,
      },
      "/docs": {
        target: "http://127.0.0.1:8800",
        changeOrigin: true,
      },
      "/openapi.json": {
        target: "http://127.0.0.1:8800",
        changeOrigin: true,
      },
    },
  },
});
