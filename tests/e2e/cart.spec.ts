import { type APIRequestContext, type Browser, expect, type Page, test } from "@playwright/test";
import { accessible, fits, noted, SESSION, settled, watch } from "./helpers";

// What is in stock, what is cheaper, and the cart. Runs after `look.spec.ts`.

const API = "/api/admin/v1";
let staff: APIRequestContext;
let page: Page;
let errors: string[];

async function call(method: string, path: string, data?: object) {
  const origin = new URL(process.env.BASE_URL ?? "").origin;
  const r = await staff.fetch(API + path, { method, data, headers: { origin } });
  expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBe(true);
  return r.status() === 204 ? null : r.json();
}
const PHONE = { viewport: { width: 360, height: 740 }, hasTouch: true, isMobile: true };
/** Somebody who has never been here. */
async function visitor(browser: Browser, path: string, options = {}) {
  const context = await browser.newContext({ storageState: undefined, ...options });
  const mistakes = watch(context);
  const shop = await context.newPage();
  await shop.goto(path);
  return { shop, mistakes };
}
async function open(path: string) {
  await page.goto(`/admin${path}`);
  await settled(page);
}
const sign = (shop: Page) => shop.getByRole("banner").getByRole("link", { name: /^Кошик/ });
/** What the shop answers. */
const told = (shop: Page) => shop.locator(".said");
/** What is to be paid, as it is written on the receipt. */
const total = (shop: Page) => shop.getByRole("region", { name: "До сплати" }).locator(".all dd");

test.describe.configure({ mode: "serial" });
test.beforeAll(async ({ playwright, baseURL, browser }) => {
  staff = await playwright.request.newContext({ baseURL, storageState: SESSION });
  const context = await browser.newContext({ storageState: SESSION });
  errors = watch(context);
  page = await context.newPage();
  // Earlier tests have changed prices many times, and here sums are read by a person.
  const scarves = (await call("GET", "/products?q=Шарф&status=active&limit=50")).items as { id: string; title: string }[];
  for (const [name, price] of [
    ["Шарф 7", "100"],
    ["Шарф 8", "200"],
  ]) {
    const id = scarves.find((p) => p.title === name)?.id;
    const { version, variants } = await call("GET", `/products/${id}`);
    const cheap = variants.map((v: object) => ({ ...v, prices: { UAH: { amount: price } } }));
    await call("PATCH", `/products/${id}`, { version, changes: { variants: cheap } });
  }
});
test.afterAll(() => staff.dispose());
test.afterEach(() => expect(errors.splice(0)).toEqual([]));

test("the owner writes how many there are", async ({ browser }) => {
  await open("/stock");
  await page.getByLabel("Назва, артикул або штрихкод").fill("Шарф 7");
  const row = page.getByRole("row", { name: /Шарф 7/ });
  await expect(row).toHaveCount(1);
  await expect(row).toContainText("Не рахуємо");
  await row.getByRole("button", { name: /^Змінити/ }).click();
  const dialog = page.getByRole("dialog", { name: "Залишок: Шарф 7" });
  await dialog.getByLabel("Скільки є").fill("3,x");
  await dialog.getByRole("button", { name: "Зберегти" }).click();
  await expect(dialog.getByText("Введіть число")).toBeVisible();
  await dialog.getByLabel("Скільки є").fill("3");
  await dialog.getByLabel("Що сталося").selectOption({ label: "Надійшли нові" });
  await dialog.getByLabel("Примітка").fill("Накладна 17");
  await dialog.getByRole("button", { name: "Зберегти" }).click();
  await noted(page, "Залишок збережено");
  await expect(row.getByRole("cell").nth(1)).toHaveText("3");
  await row.getByRole("button", { name: /^Змінити/ }).click();
  await expect(dialog.getByRole("row", { name: /Надійшло.*\+3.*Накладна 17/ })).toBeVisible();
  await accessible(page, "stock of one thing");
  await page.keyboard.press("Escape");

  const { shop } = await visitor(browser, "/sharf-7");
  await expect(shop.getByText("Лишилося 3")).toBeVisible();
  // The same number is on the page of the product.
  await row.getByRole("link", { name: "Шарф 7" }).click();
  await expect(page.getByText("Можна продати: 3")).toBeVisible();
});

test("the owner makes a discount and a code", async () => {
  await open("/promotions");
  await expect(page.getByRole("heading", { name: "Акцій ще немає" })).toBeVisible();
  await page.getByRole("link", { name: "Додати акцію" }).click();
  await page.getByRole("button", { name: "Додати акцію" }).click();
  await expect(page.getByLabel("Назва для себе")).toBeFocused();
  await page.getByLabel("Назва для себе").fill("Для підписників");
  await page.getByLabel("Назва для покупців").fill("Дякуємо, що з нами");
  await page.getByLabel("Відсоток", { exact: true }).fill("150");
  await page.getByLabel("Як вмикається").selectOption({ label: "Лише за промокодом" });
  await page.getByLabel("Код", { exact: true }).fill("ДРУЗІ");
  await page.getByRole("button", { name: "Додати акцію" }).click();
  await expect(page.getByText("Від 0 до 100.")).toBeVisible();
  await page.getByLabel("Відсоток", { exact: true }).fill("10");
  await accessible(page, "a new promotion");
  await page.getByRole("button", { name: "Додати акцію" }).click();
  await noted(page, "Акцію створено");
  await page.getByLabel("Скільки", { exact: true }).fill("5");
  await page.getByRole("button", { name: "Створити коди" }).click();
  await noted(page, "Створено: 5");
  const file = page.waitForEvent("download");
  await page.getByRole("button", { name: "Завантажити всі коди (6)" }).click();
  expect((await file).suggestedFilename()).toBe("codes.txt");

  await call("POST", "/promotions", {
    name: "Три шарфи",
    label: { uk: "Від трьохсот дешевше" },
    status: "active",
    effect: { kind: "amount", amounts: { UAH: "50" } },
    conditions: { min_total: { UAH: "300" } },
  });
  // While it is for everybody, the codes only wait, and come back as they were.
  for (const how of ["Сама, для всіх", "Лише за промокодом"]) {
    await page.getByLabel("Як вмикається").selectOption({ label: how });
    await page.getByRole("button", { name: "Зберегти" }).click();
    await noted(page, "Акцію збережено");
  }
  await expect(page.getByLabel("Код", { exact: true })).toHaveValue("ДРУЗІ");
  await open("/promotions");
  await expect(page.getByRole("row", { name: /Для підписників.*−10%.*6 кодів.*Діє/ })).toBeVisible();
  await expect(page.getByRole("row", { name: /Три шарфи.*−50/ })).toBeVisible();
});

test("a customer fills the cart and changes their mind", async ({ browser }) => {
  const { shop, mistakes } = await visitor(browser, "/sharf-7");
  await expect(sign(shop)).toHaveAccessibleName("Кошик порожній");
  await shop.getByRole("button", { name: "У кошик" }).click();
  const said = shop.getByRole("status").filter({ hasText: "Уже в кошику" });
  await expect(said).toBeVisible();
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 1 товар");
  // Two quick clicks are two pieces, and there are only three.
  await shop.getByRole("button", { name: "У кошик" }).dblclick();
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 3 товари");
  await shop.getByRole("button", { name: "У кошик" }).click();
  await expect(shop.getByRole("status").filter({ hasText: "у кошику менше, ніж ви просили" })).toBeVisible();
  await accessible(shop, "a product with a button");

  await shop.goto("/sharf-8");
  await shop.getByRole("button", { name: "У кошик" }).click();
  await shop.getByRole("link", { name: "Перейти до кошика" }).click();
  await expect(shop.getByRole("heading", { level: 1 })).toHaveText("Кошик");
  await expect(total(shop)).toHaveText("450\u00a0₴");
  await expect(shop.getByText("Від трьохсот дешевше")).toBeVisible();
  await accessible(shop, "the cart");

  // From the keyboard, and the focus stays where the work is.
  const quantity = shop.getByLabel("Кількість: Шарф 7");
  await quantity.fill("1");
  await quantity.press("Enter");
  await expect(total(shop)).toHaveText("250\u00a0₴");
  await expect(quantity).toBeFocused();
  await expect(quantity).toHaveValue("1");
  await quantity.fill("9");
  await quantity.press("Tab");
  await expect(told(shop)).toContainText("Стільки нема");
  await expect(quantity).toHaveValue("3");

  await shop.getByLabel("Промокод").fill("друзь");
  await shop.getByRole("button", { name: "Застосувати" }).click();
  await expect(told(shop)).toContainText("Такого промокоду нема");
  await expect(shop.getByLabel("Промокод")).toBeFocused();
  await shop.getByLabel("Промокод").fill("друзі");
  await shop.keyboard.press("Enter");
  await expect(shop.getByText("Дякуємо, що з нами")).toBeVisible();
  await expect(total(shop)).toHaveText("400\u00a0₴");

  await shop.getByRole("button", { name: "Прибрати Шарф 7" }).click();
  await expect(shop.getByLabel("Кількість: Шарф 7")).toHaveCount(0);
  await expect(shop.getByText(/Ще 100.*спрацює «Від трьохсот дешевше»/)).toBeVisible();
  await expect(total(shop)).toHaveText("180\u00a0₴");
  await shop.getByRole("button", { name: "Прибрати друзі" }).click();
  await expect(total(shop)).toHaveText("200\u00a0₴");
  await expect(shop.getByLabel("Промокод")).toBeFocused();
  // Nothing is lost if the page is opened again, and nothing is left when everything is taken away.
  await shop.reload();
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 1 товар");
  await shop.getByRole("button", { name: "Прибрати Шарф 8" }).click();
  await expect(shop.getByText("У кошику поки нічого нема.")).toBeVisible();
  await accessible(shop, "an empty cart");
  expect(mistakes).toEqual([]);
});

test("what has been sold out meanwhile is told", async ({ browser }) => {
  const { shop } = await visitor(browser, "/sharf-7");
  await shop.getByRole("button", { name: "У кошик" }).click();
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 1 товар");
  const found = (await call("GET", "/stock?q=Шарф 7")).items as { variant: string; title: string }[];
  const scarf = found.find((r) => r.title === "Шарф 7")?.variant;
  await call("PUT", `/variants/${scarf}/stock`, { on_hand: "0" });
  await shop.goto("/cart");
  await expect(shop.getByText("Закінчилося. Приберіть, щоб оформити решту.")).toBeVisible();
  await expect(total(shop)).toHaveText("0\u00a0₴");
  await accessible(shop, "a cart with a trouble");
  await shop.goto("/sharf-7");
  await expect(shop.getByText("Нема в наявності")).toBeVisible();
  await expect(shop.getByRole("button", { name: "У кошик" })).toHaveCount(0);
  await call("PUT", `/variants/${scarf}/stock`, { on_hand: "3" });
});

test("a bad network does nothing twice and spoils nothing that is typed", async ({ browser }) => {
  const { shop } = await visitor(browser, "/sharf-7");
  // The shop has got it, and the answer has been lost on the way.
  await shop.route("**/cart", async (route) => {
    await route.fetch();
    await route.abort();
  }, { times: 1 });
  await shop.getByRole("button", { name: "У кошик" }).click();
  await expect(shop.getByRole("heading", { level: 1 })).toHaveText("Кошик");
  await expect(shop.getByLabel("Кількість: Шарф 7")).toHaveValue("1");
  await shop.goto("/sharf-8");
  await shop.getByRole("button", { name: "У кошик" }).click();
  await shop.getByRole("link", { name: "Перейти до кошика" }).click();

  // While one line is being counted, somebody types in another one.
  let answer = () => {};
  const slow = new Promise<void>((done) => {
    answer = done;
  });
  await shop.route("**/cart", async (route) => {
    const response = await route.fetch();
    await slow;
    await route.fulfill({ response });
  }, { times: 1 });
  const [first, second] = [shop.getByLabel("Кількість: Шарф 7"), shop.getByLabel("Кількість: Шарф 8")];
  await first.fill("2");
  await first.press("Tab");
  await second.press("Control+a");
  await second.pressSequentially("1");
  const counted = shop.waitForResponse((r) => r.url().endsWith("/cart"));
  answer();
  await counted;
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 3 товари");
  await second.pressSequentially("2");
  await expect(second).toHaveValue("12");
  await second.press("Tab");
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 14 товарів");
  await expect(first).toHaveValue("2");
  await expect(second).toHaveValue("12");
  await expect(total(shop)).toHaveText("2\u00a0550\u00a0₴");

  // Five quick presses are five pieces, even if the shop answers slowly.
  await shop.route("**/cart", async (route) => {
    const response = await route.fetch();
    await new Promise((done) => setTimeout(done, 250));
    await route.fulfill({ response });
  }, { times: 7 });
  await second.fill("1");
  await second.press("Enter");
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 3 товари");
  for (let n = 0; n < 4; n += 1) await second.press("ArrowUp", { delay: 60 });
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 7 товарів");
  await expect(second).toHaveValue("5");
  await expect(shop.locator('[data-hear="total"]')).toHaveText(/^Разом 1\u00a0\d+\u00a0₴$/);

  // A code with a mistake can be corrected, and is not typed again from the beginning.
  await shop.getByLabel("Промокод").fill("друзь");
  await shop.keyboard.press("Enter");
  await expect(told(shop)).toContainText("Такого промокоду нема");
  await expect(shop.getByLabel("Промокод")).toHaveValue("друзь");

  // Going back shows what there is now, on any page.
  await shop.getByRole("link", { name: "Шарф 8" }).first().click();
  await shop.getByLabel("Кількість").fill("2");
  await shop.getByRole("button", { name: "У кошик" }).click();
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 9 товарів");
  await shop.goBack();
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 9 товарів");
  await expect(second).toHaveValue("7");
  await shop.goForward();
  await expect(sign(shop)).toHaveAccessibleName("Кошик: 9 товарів");
});

test("two people in the stock see each other's work", async () => {
  const found = (await call("GET", "/stock?q=Шарф 9")).items as { variant: string; title: string }[];
  const scarf = found.find((r) => r.title === "Шарф 9")?.variant;
  await call("PUT", `/variants/${scarf}/stock`, { on_hand: "10" });
  await open("/stock");
  await page.getByLabel("Назва, артикул або штрихкод").fill("Шарф 9");
  await page.getByRole("button", { name: /^Змінити ?: Шарф 9$/ }).click();
  const dialog = page.getByRole("dialog", { name: "Залишок: Шарф 9" });
  await dialog.getByLabel("Скільки є").fill("12");
  await call("PUT", `/variants/${scarf}/stock`, { on_hand: "7", backorder: "4" });
  await dialog.getByRole("button", { name: "Зберегти" }).click();
  await expect(dialog.getByText("Зараз там: 7.")).toBeVisible();
  await expect(dialog.getByLabel("Скільки є")).toHaveValue("12");
  await dialog.getByRole("button", { name: "Зберегти" }).click();
  await noted(page, "Залишок збережено");
  const now = (await call("GET", "/stock?q=Шарф 9")).items.find((r: { title: string }) => r.title === "Шарф 9");
  expect([now.on_hand, now.backorder], "nobody has touched the second number here").toEqual(["12", "4"]);
});

test("everything works without scripts on a phone", async ({ browser }) => {
  const { shop } = await visitor(browser, "/sharf-8", { ...PHONE, javaScriptEnabled: false });
  await shop.getByLabel("Кількість").fill("2");
  await shop.getByRole("button", { name: "У кошик" }).click();
  await expect(shop.getByRole("heading", { level: 1 })).toHaveText("Кошик");
  await expect(total(shop)).toHaveText("350\u00a0₴");
  await shop.getByLabel("Кількість: Шарф 8").fill("1");
  await shop.getByRole("button", { name: "Перерахувати" }).click();
  await expect(total(shop)).toHaveText("200\u00a0₴");
  await shop.getByLabel("Промокод").fill("нема");
  await shop.getByRole("button", { name: "Застосувати" }).click();
  await expect(told(shop)).toContainText("Такого промокоду нема");
  await fits(shop, "the cart on a phone");
  await shop.getByRole("button", { name: "Прибрати Шарф 8" }).click();
  await expect(shop.getByText("У кошику поки нічого нема.")).toBeVisible();
});

for (const colorScheme of ["light", "dark"] as const) {
  test(`screens of stock and promotions are accessible and fit a phone, ${colorScheme} theme`, async () => {
    await page.emulateMedia({ colorScheme });
    for (const path of ["/stock", "/promotions", "/promotions/new"]) {
      await open(path);
      await accessible(page, `${path}, ${colorScheme}`);
      await page.setViewportSize({ width: 360, height: 740 });
      await fits(page, `${path} on a phone`);
      await page.setViewportSize({ width: 1280, height: 720 });
    }
  });
}
