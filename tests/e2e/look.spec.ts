import { type APIRequestContext, type Browser, expect, type Page, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { accessible, fits, module, noted, OWNER, SESSION, settled, watch } from "./helpers";

// How the shop looks and where its pages lead: brands, products next to each other, themes, blocks of modules. Runs
// after the pages and menus.

const API = "/api/admin/v1";
let staff: APIRequestContext;
let page: Page;
let errors: string[];
let store: string;
let scarf: string;

async function call(method: string, path: string, data?: object) {
  const origin = new URL(process.env.BASE_URL ?? "").origin;
  const r = await staff.fetch(API + path, { method, data, headers: { origin } });
  expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBe(true);
  return r.status() === 204 ? null : r.json();
}
const product = async (name: string): Promise<string> => {
  const found = (await call("GET", `/products?q=${encodeURIComponent(name)}`)).items as { id: string; title: string }[];
  const id = found.find((p) => p.title === name)?.id;
  expect(id, name).toBeTruthy();
  return id ?? "";
};

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ playwright, baseURL, browser }) => {
  staff = await playwright.request.newContext({ baseURL, storageState: SESSION });
  const stores = (await call("GET", "/stores")) as { id: string; name: string }[];
  store = stores.find((s) => s.name === "Полиця")?.id ?? "";
  scarf = await product("Шарф смугастий");
  const context = await browser.newContext({ storageState: SESSION });
  errors = watch(context);
  page = await context.newPage();
});
test.afterAll(() => staff.dispose());
test.afterEach(() => expect(errors.splice(0)).toEqual([]));

const save = (name: string) => page.getByRole("button", { name, exact: true }).click();
async function open(path: string) {
  await page.goto(`/admin${path}`);
  await settled(page);
}
/** There are two stores, and this one is at the address of the shop itself. Other sections remember the choice. */
const ours = () => page.getByLabel("Магазин", { exact: true }).selectOption({ label: "Полиця" });
/** Files of themes ask for the password if it was long ago. */
async function confirmed(action: () => Promise<void>, then: string) {
  await action();
  const password = page.getByRole("dialog").getByLabel("Пароль", { exact: true });
  const note = page.locator("[aria-live=polite] > div").filter({ hasText: then });
  await expect(password.or(note).first()).toBeVisible();
  if (await password.isVisible()) {
    await password.fill(OWNER.password);
    await page.keyboard.press("Enter");
  }
  await noted(page, then);
}
/** Somebody who has never been here. */
async function visitor(browser: Browser, path: string, options = {}) {
  const context = await browser.newContext({ storageState: undefined, ...options });
  const mistakes = watch(context);
  const shop = await context.newPage();
  await shop.goto(path);
  return { shop, mistakes };
}
const PHONE = { viewport: { width: 360, height: 740 }, hasTouch: true, isMobile: true };

test("what is typed while a form is being saved stays", async () => {
  await open("/brands");
  await page.getByRole("link", { name: "Мотанка" }).click();
  await settled(page);
  await accessible(page, "a brand");
  const name = page.getByLabel("Назва", { exact: true });
  // A slow connection.
  await page.route("**/api/admin/v1/brands/*", async (route) => {
    if (route.request().method() === "PATCH") await new Promise((done) => setTimeout(done, 1000));
    await route.continue();
  });
  await name.fill("Мотанка і");
  await save("Зберегти");
  await name.fill("Мотанка і Ко");
  await noted(page, "Бренд збережено");
  await expect(name).toHaveValue("Мотанка і Ко");
  await page.unroute("**/api/admin/v1/brands/*");
  await page.getByLabel("Заголовок", { exact: true }).fill("Шарфи від Мотанки");
  await page.locator(".ProseMirror").click();
  await page.keyboard.type("В'яжемо з 1990 року.");
  await save("Зберегти");
  await noted(page, "Бренд збережено");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Мотанка і Ко");
});

test("a brand has a page, and all of them have a list", async ({ browser }) => {
  for (const options of [{}, PHONE]) {
    const { shop, mistakes } = await visitor(browser, "/sharf-1", options);
    await shop.locator(".brand a").click();
    await expect(shop).toHaveURL(/\/motanka$/);
    await expect(shop).toHaveTitle("Шарфи від Мотанки");
    await expect(shop.getByText("В'яжемо з 1990 року.")).toBeVisible();
    await accessible(shop, "a brand in the shop");
    await fits(shop, "a brand");
    await shop.getByRole("link", { name: "Спершу дорогі" }).click();
    await expect(shop).toHaveURL(/\/motanka\?sort=-price$/);
    await shop.getByRole("navigation", { name: "Ви тут" }).getByRole("link", { name: "Бренди" }).click();
    await accessible(shop, "all brands");
    await fits(shop, "all brands");
    await expect(shop.getByRole("link", { name: /Вівця & Ко 8 товарів/ })).toBeVisible();
    expect(mistakes).toEqual([]);
  }
});

test("a product leads to others and has tags", async ({ browser }) => {
  await open(`/products/${scarf}`);
  await page.getByRole("button", { name: "Інші товари" }).click();
  const dialog = page.getByRole("dialog");
  const add = async (n: number, name: string) => {
    await page.getByRole("button", { name: "Додати товар" }).nth(n).click();
    await dialog.getByLabel("Знайти товар").fill(name);
    await dialog.getByRole("button", { name, exact: true }).click();
    await expect(dialog).toHaveCount(0);
  };
  await add(0, "Шарф 7");
  await add(1, "Шарф 8");
  const tags = page.getByLabel("Теги", { exact: false }).first();
  await tags.fill("подарунок, на зиму");
  await page.keyboard.press("Enter");
  // What has been typed and not added is not lost.
  await tags.fill("ручна робота");
  await save("Зберегти");
  await noted(page, "Товар збережено");
  await accessible(page, "a product with relations");

  const { shop, mistakes } = await visitor(browser, "/sharf-smuhastyi");
  const block = (name: string) => shop.locator("section", { has: shop.getByRole("heading", { level: 2, name }) });
  await expect(block("Знадобиться разом із цим").getByRole("link", { name: "Шарф 7", exact: true })).toBeVisible();
  await expect(block("Схожі товари").getByRole("link", { name: "Шарф 8", exact: true })).toBeVisible();
  await accessible(shop, "a product with everything around it");
  await shop.getByRole("navigation", { name: "Теги" }).getByRole("link", { name: "ручна робота" }).click();
  await expect(shop.getByRole("heading", { level: 1 })).toHaveText("«ручна робота»");
  await expect(shop.getByText("1 товар", { exact: true })).toBeVisible();
  expect(mistakes).toEqual([]);
});

test("products are put side by side", async ({ browser }) => {
  const attributes = (await call("GET", "/attributes")) as { id: string; label: Record<string, string>; unit: string }[];
  const weight = attributes.find((a) => a.label.uk === "Вага" && a.label.en === "Weight");
  const { label, unit } = weight ?? { label: {}, unit: "" };
  await call("PUT", `/attributes/${weight?.id}`, { label, unit, filterable: true, comparable: true });
  const { shop, mistakes } = await visitor(browser, "/sharfy?sort=price");
  const bar = shop.getByRole("complementary", { name: "Порівняння" });
  await expect(bar).toBeHidden();
  const against = shop.getByRole("link", { name: /^Порівняти ?: / });
  for (let n = 0; n < 4; n++) await against.first().click();
  await expect(bar.getByRole("link")).toHaveText("Порівняння (4)");
  await against.first().click();
  await expect(bar.getByRole("status")).toContainText("щонайбільше чотири");
  await accessible(shop, "the bar with chosen products");
  // The choice outlives a part of the page that has been replaced.
  await shop.getByRole("link", { name: "Спершу дорогі" }).click();
  await shop.getByRole("link", { name: "Спершу дешеві" }).click();
  await expect(shop.getByRole("link", { name: /^Не порівнювати ?: / })).toHaveCount(4);
  await bar.getByRole("link").click();
  await expect(shop.getByRole("columnheader")).toHaveCount(4);
  await accessible(shop, "the comparison");
  await shop.getByRole("link", { name: /^Не порівнювати ?: / }).first().click();
  await expect(shop.getByRole("columnheader")).toHaveCount(3);
  // The list remembers what is on that page.
  await shop.goto("/sharfy?sort=price");
  await expect(bar.getByRole("link")).toHaveText("Порівняння (3)");
  // A link from somebody else is only looked at, and without products it is the own list again.
  const address = new URL((await bar.getByRole("link").getAttribute("href")) ?? "", shop.url());
  await shop.goto(`${address.pathname}?p=${address.searchParams.get("p")}`);
  await expect(shop.getByRole("columnheader")).toHaveCount(1);
  await shop.goto(address.pathname);
  await expect(shop.getByRole("columnheader")).toHaveCount(3);
  await shop.goto("/sharfy?sort=price");
  await bar.getByRole("button", { name: "Прибрати всі" }).click();
  await expect(bar).toBeHidden();
  expect(mistakes).toEqual([]);

  // Without scripts and on a phone: from one product to the next ones.
  const plain = await visitor(browser, "/sharf-7", { ...PHONE, javaScriptEnabled: false });
  await plain.shop.getByRole("link", { name: "Порівняти", exact: true }).click();
  await expect(plain.shop.getByRole("columnheader")).toHaveCount(1);
  await plain.shop.getByRole("heading", { name: "Додати до порівняння" }).locator("..").getByRole("link").first().click();
  await expect(plain.shop.getByRole("columnheader")).toHaveCount(2);
  await fits(plain.shop, "the comparison on a phone");
  // Weights differ, and a brand may be the same.
  const weights = plain.shop.getByRole("row", { name: /^Вага/ });
  await expect(weights).toContainText(/\d+\s?г/);
  await plain.shop.getByLabel("Лише відмінності").check();
  await expect(weights).toBeVisible();
});

test("colours of the theme are changed in a form", async ({ browser }) => {
  await open("/themes");
  await ours();
  await accessible(page, "themes");
  const ink = page.getByLabel("Текст, лінії й кнопки");
  await ink.fill("#dddddd");
  await expect(page.getByText("Погано читається на", { exact: false }).first()).toBeVisible();
  await ink.fill("#1c3d2e");
  await page.getByLabel("Шрифт заголовків").selectOption("serif");
  await page.getByLabel("Порівняння товарів").uncheck();
  await save("Зберегти");
  await noted(page, "Налаштування збережено");
  const { shop, mistakes } = await visitor(browser, "/sharfy");
  const body = shop.locator("body");
  await expect(body).toHaveCSS("color", "rgb(28, 61, 46)");
  await expect(shop.getByRole("heading", { level: 1 })).toHaveCSS("font-family", /^Georgia/);
  await expect(shop.getByRole("link", { name: /^Порівняти/ })).toHaveCount(0);
  await accessible(shop, "the shop in other colours");
  await page.getByRole("button", { name: "Як у темі" }).first().click();
  await page.getByLabel("Шрифт заголовків").selectOption("commissioner");
  await page.getByLabel("Порівняння товарів").check();
  await save("Зберегти");
  await noted(page, "Налаштування збережено");
  await shop.reload();
  await expect(body).toHaveCSS("color", "rgb(21, 24, 27)");
  expect(mistakes).toEqual([]);
});

test("files of the theme are changed as a draft, tried on and published", async ({ browser }) => {
  await open("/themes");
  await ours();
  await page.getByRole("listitem").filter({ hasText: "Shelf" }).getByRole("link", { name: "Файли" }).click();
  await settled(page);
  await page.getByLabel("Знайти файл").fill("missing");
  await page.getByRole("button", { name: /pages\/missing\.html/ }).click();
  const text = page.locator("textarea");
  await expect(text).toHaveValue(/missing-about/);
  const original = await text.inputValue();
  await text.fill("{% if %}");
  await confirmed(() => save("Зберегти в чернетку"), "Чернетку збережено");
  await expect(page.getByText("Чернетку поки не можна опублікувати")).toBeVisible();
  await expect(page.getByText("pages/missing.html:1", { exact: false })).toBeVisible();
  await accessible(page, "a broken draft of a theme");
  await text.fill(original.replace('{{ t("missing-about") }}', "Загубилися?"));
  await confirmed(() => save("Зберегти в чернетку"), "Чернетку збережено");
  await expect(page.getByText("Чернетку поки не можна опублікувати")).toHaveCount(0);

  const { shop } = await visitor(browser, "/nema");
  await expect(shop.getByText("Загубилися?")).toHaveCount(0);
  const trial = await page.getByRole("link", { name: "Приміряти" }).getAttribute("href");
  const friend = await visitor(browser, trial ?? "");
  await friend.shop.goto("/nema");
  await expect(friend.shop.getByText("Загубилися?")).toBeVisible();
  await accessible(friend.shop, "a theme that is being tried on");
  await friend.shop.getByRole("link", { name: "Повернути звичайну" }).click();
  await friend.shop.goto("/nema");
  await expect(friend.shop.getByText("Загубилися?")).toHaveCount(0);

  await save("Опублікувати");
  await confirmed(() => page.getByRole("alertdialog").getByRole("button", { name: "Опублікувати" }).click(), "Покупці вже це бачать");
  await shop.reload();
  await expect(shop.getByText("Загубилися?")).toBeVisible();
  await page.getByRole("button", { name: "Попередні версії" }).click();
  await accessible(page, "earlier versions of a theme");
  const back = page.getByRole("dialog").getByRole("row", { name: /Як у теці/ });
  await confirmed(() => back.getByRole("button", { name: "Показати цю" }).click(), "Покупці бачать вибрану версію");
  await shop.reload();
  await expect(shop.getByText("Загубилися?")).toHaveCount(0);
});

test("a module puts a block on the first page", async ({ browser }) => {
  const file = { name: "faq.rcm", mimeType: "application/zip", buffer: readFileSync(module("faq.rcm")) };
  const installed = await staff.post(`${API}/modules`, {
    multipart: { file, allow_unsigned: "true" },
    headers: { origin: new URL(process.env.BASE_URL ?? "").origin },
  });
  // Already there when the tests are repeated on the same shop.
  const said = await installed.text();
  expect(installed.ok() || said.includes("not_newer"), said).toBe(true);
  await open("/blocks");
  await ours();
  await page.getByRole("main").getByRole("link", { name: "Головна", exact: true }).click();
  await settled(page);
  await page.getByRole("button", { name: "Питання й відповіді", exact: true }).click();
  await page.getByRole("button", { name: "Додати: Питання" }).click();
  await save("Зберегти чернетку");
  await expect(page.getByText("Заповніть це поле.").first()).toBeVisible();
  await page.getByLabel("Питання", { exact: true }).last().fill("Чи можна повернути?");
  await page.getByLabel("Відповідь", { exact: true }).fill("Так.\nПротягом 14 днів.");
  await save("Зберегти чернетку");
  await noted(page, "Чернетку збережено");
  await accessible(page, "a block of a module");
  await save("Опублікувати");
  await noted(page, "Покупці вже це бачать");

  const { shop, mistakes } = await visitor(browser, "/", { ...PHONE, javaScriptEnabled: false });
  await expect(shop.getByRole("heading", { name: "Питання й відповіді" })).toBeVisible();
  const answer = shop.getByText("Протягом 14 днів.");
  await expect(answer).toBeVisible();
  await shop.getByText("Чи можна повернути?").click();
  await expect(answer).toBeHidden();
  await fits(shop, "a block of a module");
  expect(mistakes).toEqual([]);
  const seen = await visitor(browser, "/");
  await accessible(seen.shop, "the first page with a block of a module");

  // Texts of the module stand next to those of the theme.
  await open("/words");
  await ours();
  await page.getByLabel("Знайти текст").fill("acme.faq");
  await page.getByLabel("Ваш текст: acme.faq/title").fill("Часто питають");
  await save("Зберегти");
  await noted(page, "Тексти збережено");
  await seen.shop.reload();
  await expect(seen.shop.getByRole("heading", { name: "Часто питають" })).toBeVisible();
});

for (const colorScheme of ["light", "dark"] as const) {
  test(`screens about the look are accessible and fit a phone, ${colorScheme} theme`, async () => {
    test.setTimeout(120_000);
    await page.emulateMedia({ colorScheme });
    const [brand] = (await call("GET", "/brands")) as { id: string }[];
    const files = "/themes/default/files?path=pages%2Fhome.html";
    for (const path of ["/themes", "/themes/default/files", files, `/brands/${brand?.id}`, "/blocks/home", "/words"]) {
      await open(path);
      await accessible(page, `${path}, ${colorScheme}`);
      await page.setViewportSize({ width: 360, height: 740 });
      await fits(page, path);
      if (colorScheme === "light") await accessible(page, `${path} on a phone`);
      await page.setViewportSize({ width: 1280, height: 720 });
    }
  });
}
