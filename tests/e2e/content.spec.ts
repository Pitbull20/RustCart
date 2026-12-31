import { type Browser, expect, type Page, test } from "@playwright/test";
import { accessible, fits, noted, SESSION, settled, watch } from "./helpers";

// The owner writes pages and arranges blocks, menus and words, and a visitor sees it. Runs after the storefront.

test.describe.configure({ mode: "serial" });

let page: Page;
let errors: string[];
test.beforeAll(async ({ browser }) => {
  const context = await browser.newContext({ storageState: SESSION });
  errors = watch(context);
  page = await context.newPage();
});
test.afterEach(() => expect(errors.splice(0)).toEqual([]));

const save = (name: string) => page.getByRole("button", { name, exact: true }).click();
const section = async (name: string) => {
  await page.getByRole("navigation").getByRole("link", { name, exact: true }).click();
  await settled(page);
  await expect(page.getByLabel("Магазин", { exact: true }).locator("option:checked")).toHaveText("Полиця");
};
async function open(path: string) {
  await page.goto(`/admin${path}`);
  await settled(page);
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
/** Two stripes, wide enough to be a banner. */
async function banner(color: string): Promise<Buffer> {
  const canvas = await page.context().newPage();
  await canvas.setViewportSize({ width: 1200, height: 400 });
  await canvas.setContent(`<body style="margin:0;background:linear-gradient(${color} 60%, #222 60%)">`);
  const picture = await canvas.screenshot();
  await canvas.close();
  return picture;
}

test("a page is written, published and found at its address", async ({ browser }) => {
  await open("/pages/new");
  await accessible(page, "a new page");
  await save("Додати сторінку");
  await expect(page.getByLabel("Заголовок").first()).toHaveAttribute("aria-invalid", "true");
  await page.getByLabel("Заголовок").first().fill("Доставка й оплата");
  await page.locator(".ProseMirror").click();
  await page.keyboard.type("Відправляємо щодня.");
  await save("Додати сторінку");
  await page.waitForURL(/\/pages\/[0-9a-f-]{36}$/);
  await settled(page);
  await accessible(page, "a page");
  const { shop, mistakes } = await visitor(browser, "/dostavka-y-oplata");
  await expect(shop.getByRole("heading", { level: 1, name: "Доставка й оплата" })).toBeVisible();
  await expect(shop.getByText("Відправляємо щодня.")).toBeVisible();
  await accessible(shop, "a page with a text");
  // A draft disappears for strangers, but not for those who work here.
  await page.getByLabel("Опубліковано").uncheck();
  await save("Зберегти");
  await noted(page, "Сторінку збережено");
  expect((await shop.reload())?.status()).toBe(404);
  const own = await page.context().newPage();
  await own.goto("/dostavka-y-oplata");
  await expect(own.getByText("Це чернетка.", { exact: false })).toBeVisible();
  await own.close();
  await page.getByLabel("Опубліковано").check();
  await save("Зберегти");
  await noted(page, "Сторінку збережено");
  expect(mistakes).toEqual([]);
});

test("a menu of the owner replaces the one of the theme", async ({ browser }) => {
  await open("/menus");
  // There are two stores, and this one is at the address of the shop itself. Other sections remember the choice.
  await page.getByLabel("Магазин", { exact: true }).selectOption({ label: "Полиця" });
  await accessible(page, "menus");
  const header = page.locator("section", { has: page.getByRole("heading", { name: "Шапка" }) });
  const dialog = page.getByRole("dialog");
  await header.getByRole("button", { name: "Додати рядок", exact: true }).click();
  await dialog.getByLabel("Куди веде").selectOption("heading");
  await dialog.getByLabel("Назва: українська").fill("Покупцям");
  await accessible(page, "a line of a menu");
  await dialog.getByRole("button", { name: "Готово" }).click();
  await header.getByRole("button", { name: "Додати рядок усередину" }).last().click();
  await dialog.getByLabel("Куди веде").selectOption("page");
  await dialog.getByRole("combobox", { name: "Сторінка" }).last().fill("Доставка");
  await page.keyboard.press("Enter");
  await dialog.getByRole("button", { name: "Готово" }).click();
  await header.getByRole("button", { name: "Зберегти" }).click();
  await noted(page, "Меню збережено");

  for (const [what, options] of [
    ["the header", {}],
    ["the header on a phone", PHONE],
  ] as const) {
    const { shop, mistakes } = await visitor(browser, "/", options);
    const lines = shop.getByRole("navigation", { name: "Меню" });
    await lines.getByText("Покупцям").click();
    await accessible(shop, what);
    await fits(shop, what);
    await lines.getByRole("link", { name: "Доставка й оплата" }).click();
    await expect(shop).toHaveURL(/\/dostavka-y-oplata$/);
    await lines.getByText("Покупцям").click();
    await expect(lines.getByRole("link", { name: "Доставка й оплата" })).toHaveAttribute("aria-current", "true");
    expect(mistakes).toEqual([]);
  }
});

test("blocks are prepared, looked at, published and taken back", async ({ browser }) => {
  await section("Блоки");
  await accessible(page, "blocks");
  await page.getByRole("main").getByRole("link", { name: "Головна", exact: true }).click();
  await settled(page);
  // What the theme shows is already here: it is changed, not built from nothing.
  await expect(page.getByRole("button", { name: /^Категорії Усі верхнього рівня/ })).toBeVisible();
  await page.getByRole("button", { name: "Банер", exact: true }).last().click();
  await page.getByRole("button", { name: "Додати зображення" }).click();
  const files = [await banner("#ffd91a"), await banner("#2c5da8")].map((buffer, n) => ({
    name: `banner-${n}.png`,
    mimeType: "image/png",
    buffer,
  }));
  const dialog = page.getByRole("dialog");
  await dialog.locator("input[type=file]").setInputFiles(files);
  await expect(dialog.getByRole("button", { name: /2/ }).last()).toBeEnabled();
  await dialog.getByRole("button", { name: /2/ }).last().click();
  await page.getByLabel("Заголовок під зображенням").nth(0).fill("Зимова знижка");
  await page.getByLabel("Що на зображенні").nth(1).fill("Синя смуга");
  await save("Зберегти чернетку");
  await noted(page, "Чернетку збережено");
  await accessible(page, "the editor of blocks");

  const { shop, mistakes } = await visitor(browser, "/");
  await expect(shop.getByText("Зимова знижка", { exact: true })).toHaveCount(0);
  const draft = await page.getByRole("link", { name: "Подивитися чернетку" }).getAttribute("href");
  await shop.goto(draft ?? "");
  await expect(shop.getByText("Зимова знижка", { exact: true })).toBeVisible();
  await expect(shop.getByText("Це чернетка блоків.", { exact: false })).toBeVisible();

  await save("Опублікувати");
  await noted(page, "Покупці вже це бачать");
  await shop.goto("/");
  await accessible(shop, "banners");
  await fits(shop, "banners");
  const second = shop.getByRole("img", { name: "Синя смуга" });
  await expect(second).not.toBeInViewport();
  await shop.getByRole("link", { name: "Банер 2" }).click();
  await expect(second).toBeInViewport({ ratio: 0.5 });
  expect(new URL(shop.url()).hash, "the way back is not filled with banners").toBe("");
  // The same without scripts and on a phone.
  const plain = await visitor(browser, "/", { ...PHONE, javaScriptEnabled: false });
  await plain.shop.getByRole("link", { name: "Банер 2" }).click();
  await expect(plain.shop.getByRole("img", { name: "Синя смуга" })).toBeInViewport({ ratio: 0.5 });
  await fits(plain.shop, "banners on a phone");

  await page.getByRole("button", { name: "Попередні версії" }).click();
  await accessible(page, "earlier versions");
  await dialog
    .getByRole("row", { name: /Як у темі/ })
    .getByRole("button", { name: "Показати цю" })
    .click();
  await noted(page, "Покупці бачать вибрану версію");
  await shop.reload();
  await expect(shop.getByText("Зимова знижка", { exact: true })).toHaveCount(0);
  expect(mistakes).toEqual([]);
});

test("a menu goes back to the one of the theme, but not without a question", async () => {
  await section("Меню");
  const footer = page.locator("section", { has: page.getByRole("heading", { name: "Підвал" }) });
  const dialog = page.getByRole("dialog");
  const add = async (words: string) => {
    await footer.getByRole("button", { name: "Додати рядок", exact: true }).click();
    await dialog.getByLabel("Куди веде").selectOption("url");
    await dialog.getByRole("textbox", { name: "Адреса" }).fill("/dostavka-y-oplata");
    await dialog.getByLabel("Назва: українська").fill(words);
    await dialog.getByRole("button", { name: "Готово" }).click();
    await footer.getByRole("button", { name: "Зберегти" }).click();
    await expect(footer.getByRole("button", { name: "Зберегти" })).toHaveAttribute("aria-disabled", "true");
  };
  await add("Умови");
  await footer.getByRole("button", { name: "Як у темі" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Скасувати" }).click();
  await expect(footer.getByText("Умови")).toBeVisible();
  await footer.getByRole("button", { name: "Як у темі" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Як у темі" }).click();
  await expect(footer.getByText("Умови")).toHaveCount(0);
  // What is on the screen is what there is, so it can be changed again.
  await add("Правила");
  await expect(footer.getByText("Правила")).toBeVisible();
});

test("a mistake in a block is shown where it is", async () => {
  await section("Блоки");
  await page.getByRole("main").getByRole("link", { name: "Результати пошуку", exact: true }).click();
  await settled(page);
  await page.getByRole("button", { name: "Товари", exact: true }).last().click();
  await page.getByRole("button", { name: /^Товари Найновіші/ }).click();
  await page.getByLabel("Які товари").selectOption("category");
  await page.keyboard.press("Escape");
  await save("Зберегти чернетку");
  await expect(page.getByText("Заповніть це поле.")).toBeVisible();
  await page.getByLabel("Які товари").selectOption("newest");
  // A mistake in a language that is not open now opens it.
  await page.getByRole("button", { name: /^англійська/i }).click();
  await page.getByLabel("Заголовок", { exact: true }).fill("x".repeat(201));
  await page.getByRole("button", { name: /^українська/i }).click();
  await save("Зберегти чернетку");
  await expect(page.getByLabel("Заголовок", { exact: true })).toHaveAttribute("aria-invalid", "true");
  await page.getByLabel("Заголовок", { exact: true }).fill("Fresh");
  await save("Зберегти чернетку");
  await noted(page, "Чернетку збережено");
  await save("Викинути чернетку");
  await page.getByRole("alertdialog").getByRole("button", { name: "Викинути чернетку" }).click();
  await noted(page, "Чернетку викинуто");
});

test("one category has blocks of its own", async ({ browser }) => {
  await page.getByRole("navigation").getByRole("link", { name: "Категорії", exact: true }).click();
  await settled(page);
  await page.getByText("Шарфи", { exact: true }).first().click();
  await page.getByRole("link", { name: "Блоки цієї сторінки" }).click();
  await settled(page);
  await expect(page.getByRole("link", { name: "Шарфи" })).toBeVisible();
  const top = page.locator("section", { has: page.getByRole("heading", { name: "Над товарами" }) });
  await top.getByRole("button", { name: "Текст", exact: true }).click();
  await top.locator(".ProseMirror").click();
  await page.keyboard.type("Шарфи в'яжемо самі.");
  await save("Зберегти чернетку");
  await noted(page, "Чернетку збережено");
  await save("Опублікувати");
  await noted(page, "Покупці вже це бачать");
  const { shop } = await visitor(browser, "/sharfy");
  await expect(shop.getByText("Шарфи в'яжемо самі.")).toBeVisible();
  await shop.goto("/vovniani");
  await expect(shop.getByText("Шарфи в'яжемо самі.")).toHaveCount(0);
});

test("words of the shop are changed, and a broken one is not saved", async ({ browser }) => {
  await section("Тексти");
  await page.getByLabel("Знайти текст").fill("products-found");
  const field = page.getByLabel("Ваш текст: products-found");
  await field.fill("Речей: { $count");
  await save("Зберегти");
  await expect(page.getByText("Дужки не закрито", { exact: false })).toBeVisible();
  await accessible(page, "words");
  await field.fill("Речей: { $count_text }");
  await save("Зберегти");
  await noted(page, "Тексти збережено");
  const { shop } = await visitor(browser, "/sharfy");
  await expect(shop.getByText(/^Речей: \d+$/)).toBeVisible();
  // Another language is another page: what has not been saved is asked about.
  await field.fill("Штук: { $count_text }");
  await page.getByLabel("Мова", { exact: true }).last().selectOption("en");
  await page.getByRole("alertdialog").getByRole("button", { name: "Залишитися" }).click();
  await expect(field).toHaveValue("Штук: { $count_text }");
  await field.fill("");
  await save("Зберегти");
  await noted(page, "Тексти збережено");
  await shop.reload();
  await expect(shop.getByText(/^Речей:/)).toHaveCount(0);
});
