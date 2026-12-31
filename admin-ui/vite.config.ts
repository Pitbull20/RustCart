import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

/** The server for `npm run dev`. It accepts changes only from its own address, so the proxy pretends to be it. */
const server = process.env.RUSTCART_URL ?? "http://localhost:8080";
const proxy = {
  target: server,
  changeOrigin: true,
  configure: (p: {
    on(event: "proxyReq", f: (r: { getHeader(n: string): unknown; setHeader(n: string, v: string): void }) => void): unknown;
  }) =>
    p.on("proxyReq", (r) => {
      if (r.getHeader("origin")) r.setHeader("origin", new URL(server).origin);
    }),
};

export default defineConfig({
  base: "/admin/",
  plugins: [react()],
  build: {
    // The Content-Security-Policy of the server allows neither inline scripts nor `data:` fonts.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    // The licenses of what we bundle demand to be shipped along.
    license: { fileName: "licenses.md" },
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            // Changes rarely, so browsers keep it through updates of the shop.
            { name: "react", test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/, priority: 2 },
            // What every page needs goes in one file; otherwise a page would wait for two dozen tiny ones.
            { name: "base", test: /src[\\/](api|app|lib|ui)[\\/]/, priority: 1 },
            // Forms of the catalogue are large, and pages about anything else should not wait for them.
            {
              name: "catalog",
              test: /src[\\/](editor|pages[\\/](attributes|catalog|categories|imports|options|products))[\\/]/,
              minShareCount: 2,
              priority: 1,
            },
            { name: "shared", minShareCount: 2 },
          ],
        },
      },
    },
  },
  server: { proxy: { "/api": proxy, "/files": proxy } },
  test: { include: ["src/**/*.test.ts"] },
});
