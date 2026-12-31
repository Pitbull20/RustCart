import { type APIRequestContext, type Browser, expect, type Page, test } from "@playwright/test";
import { accessible, fits, SESSION, watch } from "./helpers";

// The storefront as a visitor uses it. Runs after the catalogue, in the store that has no domain of its own.

const API = "/api/admin/v1";
let staff: APIRequestContext;

/** The admin API by the session of the owner. The browser adds `Origin` to such requests by itself. */
async function call(method: string, path: string, data?: object) {
  const origin = new URL(process.env.BASE_URL ?? "").origin;
  const r = await staff.fetch(API + path, { method, data, headers: { origin } });
  expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBe(true);
  return r.status() === 204 ? null : r.json();
}
/** Somebody who has never been here. */
async function visitor(browser: Browser, options = {}): Promise<{ page: Page; errors: string[] }> {
  const context = await browser.newContext({ storageState: undefined, ...options });
  const errors = watch(context);
  return { page: await context.newPage(), errors };
}
const both = (uk: string, en: string) => ({ uk: { name: uk }, en: { name: en } });
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==", "base64");

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ playwright, baseURL }) => {
  staff = await playwright.request.newContext({ baseURL, storageState: SESSION });
  const stores = (await call("GET", "/stores")) as { id: string; domains: string[] }[];
  const store = stores.find((s) => s.domains.length === 0);
  expect(store, "a store without a domain is served at the address of the shop itself").toBeTruthy();
  await call("PATCH", `/stores/${store?.id}`, {
    name: "Полиця",
    status: "live",
    country: "UA",
    locales: ["uk", "en"],
    currencies: ["UAH", "EUR"],
  });
  const picture = await staff.post(`${API}/media`, {
    multipart: { file: { name: "red.png", mimeType: "image/png", buffer: PNG } },
    headers: { origin: new URL(baseURL ?? "").origin },
  });
  const media = (await picture.json()).id;
  const color = await call("POST", "/options", {
    label: { uk: "Відтінок", en: "Shade" },
    display: "swatch",
    values: [
      { label: { uk: "Сірий", en: "Grey" }, swatch: "#808080" },
      { label: { uk: "Синій", en: "Blue" }, swatch: "#2c5da8" },
    ],
  });
  const size = await call("POST", "/options", {
    label: { uk: "Довжина", en: "Length" },
    display: "select",
    values: [{ label: { uk: "Короткий", en: "Short" } }, { label: { uk: "Довгий", en: "Long" } }],
  });
  const options = (await call("GET", "/options")) as { id: string; values: { id: string }[] }[];
  const values = (id: string) => options.find((o) => o.id === id)?.values.map((v) => v.id) ?? [];
  const [grey, blue] = values(color.id);
  const [short, long] = values(size.id);
  const root = (await call("POST", "/categories", { changes: { translations: both("Шарфи", "Scarves") } })).id;
  const inside = (await call("POST", "/categories", { parent_id: root, changes: { translations: both("Вовняні", "Woollen") } })).id;
  await call("POST", "/products", {
    status: "active",
    categories: [inside],
    media: [media],
    options: [color.id, size.id],
    translations: {
      uk: { name: "Шарф смугастий", summary: "Теплий", description_html: "<p>Зв'язаний <strong>вручну</strong>.</p>" },
      en: { name: "Striped scarf" },
    },
    variants: [
      { sku: "SC-GREY-S", values: [grey, short], prices: { UAH: { amount: "500" }, EUR: { amount: "11" } } },
      { sku: "SC-GREY-L", values: [grey, long], prices: { UAH: { amount: "650" }, EUR: { amount: "14" } } },
      { sku: "SC-BLUE-S", values: [blue, short], prices: { UAH: { amount: "450", compare_at: "1500" }, EUR: { amount: "10" } } },
    ],
  });
  for (let n = 1; n <= 26; n++) {
    const variants = [{ prices: { UAH: { amount: `${100 + n}` } } }];
    await call("POST", "/products", { status: "active", categories: [root], translations: { uk: { name: `Шарф ${n}` } }, variants });
  }
});
test.afterAll(() => staff.dispose());

test("visitor finds a product and chooses a variant", async ({ browser }) => {
  const { page, errors } = await visitor(browser);
  await page.goto("/");
  await page.getByText("Каталог", { exact: true }).click();
  await page.getByRole("navigation", { name: "Каталог" }).getByRole("link", { name: "Шарфи" }).click();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Шарфи");
  await expect(page.getByText("27 товарів")).toBeVisible();
  await page.getByRole("link", { name: "Далі" }).click();
  await expect(page).toHaveURL(/\?page=2$/);
  await page.getByRole("link", { name: "Спершу дорогі" }).click();
  await page.getByRole("link", { name: "Шарф смугастий" }).click();

  const tag = page.locator(".cost .tag");
  await expect(tag).toHaveText("500 ₴");
  // Only a part of the page is replaced: this mark would not survive a reload.
  await page.evaluate(() => document.body.setAttribute("data-mark", "1"));
  await page.getByRole("link", { name: "Синій" }).click();
  await expect(tag).toContainText("450 ₴");
  await expect(tag).toHaveClass(/sale/);
  await expect(page).toHaveURL(/\?sku=SC-BLUE-S$/);
  await expect(page.getByRole("link", { name: "Синій" })).toBeFocused();
  // There is no long blue one, so the colour has to change together with the length.
  await page.getByText("Довжина: Короткий").click();
  await page.getByRole("link", { name: /Довгий/ }).click();
  await expect(page.locator(".sku")).toContainText("SC-GREY-L");
  await expect(page.locator("body")).toHaveAttribute("data-mark", "1");
  // The switch in the header knows about the choice too.
  await page.getByText("UK · UAH").click();
  await page.getByRole("link", { name: "EUR" }).click();
  await expect(tag).toHaveText("14 €");
  await expect(page.locator(".sku")).toContainText("SC-GREY-L");
  expect(errors).toEqual([]);
});

test("everything works without scripts", async ({ browser }) => {
  const { page } = await visitor(browser, { javaScriptEnabled: false });
  await page.goto("/sharfy");
  await page.getByText("Каталог", { exact: true }).click();
  await page.getByRole("navigation", { name: "Каталог" }).getByRole("link", { name: "Вовняні" }).click();
  await page.getByRole("link", { name: "Шарф смугастий" }).click();
  await page.getByRole("link", { name: "Синій" }).click();
  await expect(page.locator(".sku")).toContainText("SC-BLUE-S");
  await page.getByText("UK · UAH").click();
  await page.getByRole("link", { name: "EUR" }).click();
  await expect(page.locator(".cost .tag")).toHaveText("10 €");
  await expect(page).toHaveURL(/\?sku=SC-BLUE-S$/);
});

test("language and currency are kept on the way", async ({ browser }) => {
  const { page, errors } = await visitor(browser);
  await page.goto("/sharf-smuhastyi");
  await page.getByText("UK · UAH").click();
  await page.getByRole("link", { name: "English" }).click();
  await expect(page).toHaveURL(/\/en\/striped-scarf$/);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Striped scarf");
  await page.getByText("EN · UAH").click();
  await page.getByRole("link", { name: "EUR" }).click();
  await expect(page.locator(".cost .tag")).toHaveText("€11");
  await page.getByRole("link", { name: "Woollen" }).click();
  await expect(page).toHaveURL(/\/en\/woollen$/);
  await expect(page.getByText("from €10")).toBeVisible();
  expect(errors).toEqual([]);
});

test("keyboard is enough", async ({ browser }) => {
  const { page } = await visitor(browser);
  await page.goto("/sharfy");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("link", { name: "До головного" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("main")).toBeFocused();
  const menu = page.locator(".catalog > summary");
  await menu.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("navigation", { name: "Каталог" })).toBeVisible();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("navigation", { name: "Каталог" })).toBeHidden();
  await expect(menu).toBeFocused();
});

for (const [device, viewport] of [["computer", { width: 1280, height: 800 }], ["phone", { width: 360, height: 740 }]] as const) {
  test(`every page is accessible and fits a ${device}`, async ({ browser }) => {
    const { page } = await visitor(browser, { viewport });
    for (const path of ["/", "/sharfy", "/vovniani", "/sharf-smuhastyi?sku=SC-BLUE-S", "/en/striped-scarf", "/en/sharf-7", "/nema"]) {
      await page.goto(path);
      await page.evaluate(() => document.fonts.ready);
      await accessible(page, path);
      await fits(page, path);
    }
    await page.goto("/sharf-smuhastyi");
    for (const drop of await page.locator("details > summary").all()) {
      await drop.click();
      await accessible(page, "an open menu");
      await fits(page, "an open menu");
    }
  });
}

test("a changed address leads to the new one", async ({ browser }) => {
  const list = (await call("GET", "/products?q=Шарф 26")) as { items: { id: string }[] };
  await call("PATCH", `/products/${list.items[0]?.id}`, { changes: { addresses: { uk: "naiteplishyi" } } });
  const { page } = await visitor(browser);
  await page.goto("/sharf-26");
  await expect(page).toHaveURL(/\/naiteplishyi$/);
  const gone = await page.goto("/nema-takoi");
  expect(gone?.status()).toBe(404);
  await page.getByRole("link", { name: "На головну" }).click();
  await expect(page).toHaveURL(/\/$/);
});
