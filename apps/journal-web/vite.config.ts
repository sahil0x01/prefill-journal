import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  worker: { format: "es" },
  server: {
    port: 5182,
    // Sign-in, the account and billing belong to the shared prefill account service (prefill-accounts).
    proxy: {
      "/api/auth": "http://127.0.0.1:8090",
      "/api/account": "http://127.0.0.1:8090",
      "/api/billing": "http://127.0.0.1:8090",
      "/api": "http://127.0.0.1:8082",
    },
  },
});
