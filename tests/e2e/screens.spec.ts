import { type Page, test } from "@playwright/test";
import { module, OUT, repack, SESSION, settled } from "./helpers";

// Pictures of every screen of the shop that `shop.spec.ts` has left behind, to be looked at by a person:
//   tests/e2e/run.sh --keep --project=screens
/** The first answer to saving a person is made up; what the page does next is real. */
async function refusedOnce(p: Page, code: string) {
  await open["staff-person"]?.(p);
  await p.route("**/api/admin/v1/staff/*", (r) => r.fulfill({ status: 403, json: { status: 403, code, detail: "" } }), {
    times: 1,
  });
  await p.getByLabel("Ім'я").fill("Тарас Г. Бондар");
  await p.getByRole("button", { name: "Зберегти" }).click();
  await p.getByRole("dialog").waitFor();
}
const open: Record<string, (page: Page) => Promise<unknown>> = {
  home: (p) => p.goto("/admin/"),
  profile: (p) => p.goto("/admin/profile"),
  stores: (p) => p.goto("/admin/stores"),
  "store-new": (p) => p.goto("/admin/stores/new"),
  store: async (p) => {
    await p.goto("/admin/stores");
    await p.getByRole("main").getByRole("link", { name: "Кава й чай" }).click();
  },
  files: (p) => p.goto("/admin/files"),
  "files-details": async (p) => {
    await p.goto("/admin/files");
    await p.getByRole("button", { name: /чашка/ }).click();
  },
  staff: (p) => p.goto("/admin/staff"),
  "staff-new": (p) => p.goto("/admin/staff/new"),
  "staff-person": async (p) => {
    await p.goto("/admin/staff");
    await p.getByRole("main").getByRole("link", { name: "Тарас Бондар" }).click();
  },
  "staff-reset": async (p) => {
    await open["staff-person"]?.(p);
    await p.getByRole("button", { name: "Видати нове посилання" }).click();
  },
  "confirm-password": (p) => refusedOnce(p, "confirm_required"),
  "two-factor-needed": (p) => refusedOnce(p, "mfa_setup_required"),
  "two-factor-setup": async (p) => {
    await refusedOnce(p, "mfa_setup_required");
    await p.getByRole("dialog").getByRole("button", { name: "Налаштувати" }).click();
    await p.getByRole("img", { name: /QR-код/ }).waitFor();
  },
  "two-factor-codes": async (p) => {
    await open["two-factor-setup"]?.(p);
    const codes = Array.from({ length: 10 }, (_, i) => `abcd${i}-efgh${i}-jkmn${i}q`);
    await p.route("**/api/admin/v1/auth/totp", (r) => r.fulfill({ json: { codes } }), { times: 1 });
    await p.getByLabel("Код", { exact: true }).fill("123456");
    await p.getByRole("dialog").getByRole("button", { name: "Увімкнути" }).click();
    await p.getByRole("button", { name: "Коди збережено" }).waitFor();
  },
  roles: (p) => p.goto("/admin/roles"),
  "role-new": (p) => p.goto("/admin/roles/new"),
  keys: (p) => p.goto("/admin/api-keys"),
  "key-new": (p) => p.goto("/admin/api-keys/new"),
  modules: (p) => p.goto("/admin/modules"),
  "module-install": (p) => p.goto("/admin/modules/install"),
  "module-consent": async (p) => {
    await p.goto("/admin/modules/install");
    await p.getByLabel("Пакет модуля, .rcm").setInputFiles(module("nova-post.rcm"));
    await p.getByText("Що він зможе робити").waitFor();
  },
  "module-consent-update": async (p) => {
    await p.goto("/admin/modules/install");
    const manifest = (m: string) =>
      `${m.replace('version = "0.1.0"', 'version = "0.9.0"')}\n[permissions]\nnet = ["rates.example.com"]\nkv = true\n`;
    await p
      .getByLabel("Пакет модуля, .rcm")
      .setInputFiles({ name: "x.rcm", mimeType: "application/zip", buffer: repack("flat-rate.rcm", { manifest }) });
    await p.getByText("Що він зможе робити").waitFor();
  },
  module: (p) => p.goto("/admin/modules/acme.flat-rate"),
  "module-settings": (p) => p.goto("/admin/modules/acme.flat-rate/settings"),
  "module-log": (p) => p.goto("/admin/modules/acme.flat-rate/log"),
  settings: (p) => p.goto("/admin/settings"),
  health: (p) => p.goto("/admin/health"),
  audit: (p) => p.goto("/admin/audit"),
  search: async (p) => {
    await p.goto("/admin/");
    await settled(p);
    await p.keyboard.press("Control+k");
  },
  menu: async (p) => {
    await p.goto("/admin/");
    await settled(p);
    const button = p.getByRole("button", { name: "Відкрити меню" });
    if (await button.isVisible()) await button.click();
  },
  "sign-in": async (p) => {
    await p.context().clearCookies();
    await p.goto("/admin/");
  },
  link: (p) => p.goto("/admin/link#a-link-that-was-used"),
};

test.use({ storageState: SESSION });
for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [1280, 360]) {
    test(`${colorScheme}, ${width}`, async ({ page }) => {
      test.setTimeout(180_000);
      await page.emulateMedia({ colorScheme });
      await page.setViewportSize({ width, height: 800 });
      for (const [name, go] of Object.entries(open)) {
        await go(page);
        await settled(page);
        await page.screenshot({ path: `${OUT}/screens/${name}-${width}-${colorScheme}.png`, fullPage: true });
      }
    });
  }
}
