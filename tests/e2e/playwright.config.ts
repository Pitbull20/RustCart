import { tmpdir } from "node:os";
import { defineConfig, devices } from "@playwright/test";

/**
 * Needs a running server with an empty shop:
 *   BASE_URL    its address, for example http://dev:8080/
 *   OWNER_LINK  the link for creating the owner, which the server prints on the first start
 *   MODULES     a folder with flat-rate.rcm and nova-post.rcm
 *   OUT         a folder for pictures and traces, `results` by default
 */
export default defineConfig({
  testDir: ".",
  // The tests tell one story: a shop from the first link to a working module. They share one server.
  workers: 1,
  fullyParallel: false,
  retries: 0,
  timeout: 60_000,
  reporter: [["list"]],
  outputDir: `${process.env.OUT ?? "results"}/traces`,
  use: {
    ...devices["Desktop Chrome"],
    // The complete browser: the default headless one is a separate program that behaves a bit differently.
    channel: "chromium",
    baseURL: process.env.BASE_URL,
    locale: "uk-UA",
    timezoneId: "Europe/Kyiv",
    trace: "retain-on-failure",
    // Next to the traces by default. When that is a folder of another system seen through Docker, the browser cannot
    // finish writing there and calls the download "canceled".
    launchOptions: { downloadsPath: `${tmpdir()}/downloads` },
  },
  projects: [
    // `--project=shop` runs both, in this order: the catalogue needs the owner and the stores from the first part.
    { name: "foundation", testMatch: "shop.spec.ts" },
    { name: "shop", testMatch: "catalog.spec.ts", dependencies: ["foundation"] },
    // Pictures of every screen for looking at them with one's own eyes. Run after `shop`, on the same server.
    { name: "screens", testMatch: "screens.spec.ts" },
  ],
});
