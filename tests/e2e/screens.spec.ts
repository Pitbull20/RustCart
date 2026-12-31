import { type Page, test } from "@playwright/test";
import { module, OUT, repack, SESSION, settled } from "./helpers";

// Pictures of every screen of the shop that the other two have left behind, to be looked at by a person:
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
  taxes: (p) => p.goto("/admin/taxes"),
  "tax-rate": async (p) => {
    await p.goto("/admin/taxes");
    await p.getByRole("button", { name: "Додати ставку" }).click();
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
  products: (p) => p.goto("/admin/products"),
  "products-filters": async (p) => {
    await p.goto("/admin/products?q=чай&category=none");
    await settled(p);
    const button = p.getByRole("button", { name: /^Фільтри/ });
    if (await button.isVisible()) await button.click();
  },
  "products-selected": async (p) => {
    await p.goto("/admin/products");
    for (const name of ["Чай чорний цейлонський", "Футболка бавовняна"])
      await p.getByRole("checkbox", { name: `Вибрати ${name}` }).check();
  },
  "products-prices": async (p) => {
    await open["products-selected"]?.(p);
    await p.getByRole("button", { name: "Змінити…" }).click();
    await p.getByLabel("Що зробити").selectOption("change_prices");
    await p.getByLabel("На скільки відсотків").fill("15");
    await p.getByText("Наприклад").waitFor();
  },
  "products-export": async (p) => {
    await p.goto("/admin/products");
    await p.getByRole("button", { name: "Експорт" }).click();
  },
  "products-delete": async (p) => {
    await open["products-selected"]?.(p);
    await p.getByRole("button", { name: "Видалити" }).click();
  },
  "product-new": (p) => p.goto("/admin/products/new"),
  "product-simple": async (p) => {
    await p.goto("/admin/products");
    await p.getByRole("link", { name: /^Чай/ }).first().click();
  },
  product: async (p) => {
    await p.goto("/admin/products");
    await p.getByRole("link", { name: "Футболка бавовняна" }).click();
    await p.getByRole("textbox", { name: "Повний опис" }).waitFor();
  },
  "product-address": async (p) => {
    await open.product?.(p);
    const seo = p.getByRole("button", { name: "Для пошукових систем" });
    if ((await seo.getAttribute("aria-expanded")) === "false") await seo.click();
  },
  "product-variant": async (p) => {
    await open.product?.(p);
    await p.getByRole("button", { name: "M / Чорний: усе про варіант" }).click();
  },
  "product-variants": async (p) => {
    await open.product?.(p);
    await p.getByRole("button", { name: "Змінити набір" }).click();
  },
  "product-categories": async (p) => {
    await open.product?.(p);
    await p.getByRole("button", { name: "Вибрати категорії…" }).click();
    await p.getByRole("tree").waitFor();
  },
  "product-library": async (p) => {
    await open.product?.(p);
    await p.getByRole("button", { name: "З медіатеки" }).click();
    await p.getByRole("list", { name: "Усі зображення" }).waitFor();
  },
  "product-mistakes": async (p) => {
    await open.product?.(p);
    await p.getByLabel("Ціна: S / Білий", { exact: true }).fill("дорого");
    await p.getByRole("button", { name: "Вид і кількість" }).click();
    await p.getByLabel("Найбільша кількість").fill("0");
    await p.getByRole("button", { name: "Зберегти", exact: true }).click();
  },
  "product-history": async (p) => {
    await open.product?.(p);
    await p.getByRole("link", { name: "Історія" }).click();
    await p.getByText("Подробиці").first().click();
  },
  import: (p) => p.goto("/admin/products/import"),
  "import-done": async (p) => {
    await p.goto("/admin/products/import");
    await p.getByRole("link", { name: "товари.csv" }).first().click();
  },
  "import-ready": async (p) => {
    await p.goto("/admin/products/import");
    const file = "Артикул;Назва;Ціна;Нотатки\nTEE-S-B;;499;\nNEW-1;Шапка;дорого;x\nNEW-2;Шарф;350;x\n";
    await p.getByLabel("Файл із товарами").setInputFiles({ name: "зима.csv", mimeType: "text/csv", buffer: Buffer.from(file) });
    await p.getByRole("heading", { name: "Що буде" }).waitFor();
  },
  /** Shops seldom break in the middle of an import, so the state is made up. */
  "import-stuck": async (p) => {
    await p.route(/\/imports\/[\w-]+$/, async (r) => {
      const response = await r.fetch();
      await r.fulfill({ response, json: { ...(await response.json()), state: "stuck", processed: 3 } });
    });
    await open["import-done"]?.(p);
    await p.getByRole("alert").waitFor();
    await p.unrouteAll({ behavior: "wait" });
  },
  categories: async (p) => {
    await p.goto("/admin/categories");
    await p.getByRole("button", { name: "Розгорнути все" }).click();
  },
  category: async (p) => {
    await p.goto("/admin/categories");
    await p.getByRole("tree").getByRole("link", { name: "Напої" }).click();
  },
  "category-new": (p) => p.goto("/admin/categories/new"),
  brands: (p) => p.goto("/admin/brands"),
  brand: async (p) => {
    await p.goto("/admin/brands");
    await p.getByRole("button", { name: "Полотно" }).click();
  },
  options: (p) => p.goto("/admin/options"),
  option: async (p) => {
    await p.goto("/admin/options");
    await p.getByRole("main").getByRole("link", { name: "Колір" }).click();
  },
  attributes: (p) => p.goto("/admin/attributes"),
  attribute: async (p) => {
    await p.goto("/admin/attributes");
    await p.getByRole("main").getByRole("link", { name: "Матеріал" }).click();
  },
  "attribute-new": (p) => p.goto("/admin/attributes/new"),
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

/** Long lists are drawn only near the visible part, so in a picture of a whole page they would have holes. */
const drawEverything = (p: Page) =>
  p.evaluate(() => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync("* { content-visibility: visible !important }");
    document.adoptedStyleSheets.push(sheet);
  });

test.use({ storageState: SESSION });
for (const colorScheme of ["light", "dark"] as const) {
  for (const width of [1280, 360]) {
    test(`${colorScheme}, ${width}`, async ({ page }) => {
      test.setTimeout(300_000);
      await page.emulateMedia({ colorScheme });
      await page.setViewportSize({ width, height: 800 });
      for (const [name, go] of Object.entries(open)) {
        await go(page);
        await settled(page);
        // What is below comes only when it is about to be seen.
        await page.waitForLoadState("networkidle");
        await drawEverything(page);
        await page.screenshot({ path: `${OUT}/screens/${name}-${width}-${colorScheme}.png`, fullPage: true });
      }
    });
  }
}
