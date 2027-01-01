import { readFileSync } from "node:fs";
import { type APIRequestContext, type Browser, expect, type Page, test } from "@playwright/test";
import { accessible, fits, module, noted, OWNER, SESSION, settled, watch } from "./helpers";

// From the cart to the order, and what happens to it afterwards. Runs last.

const API = "/api/admin/v1";
let staff: APIRequestContext;
/** The owner in the admin panel. */
let page: Page;
let errors: string[];
let store: string;
let taxClass: string;
/** Things that cost 100 and 200, and that nobody counts. */
let goods: string[];

async function call(method: string, path: string, data?: object) {
  const origin = new URL(process.env.BASE_URL ?? "").origin;
  const r = await staff.fetch(API + path, { method, data, headers: { origin } });
  expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBe(true);
  return r.status() === 204 ? null : r.json();
}
const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const step = (price: string) => [{ from: "0", amounts: { UAH: price } }];
/** A post office for 60, a courier for 90 in Ukraine and 400 in Poland, and a pickup. */
function selling(post = "60") {
  const shippings = [
    { kind: "branch", label: { uk: "Пошта", en: "Post" }, areas: [{ countries: ["UA"], steps: step(post) }] },
    {
      kind: "address",
      label: { uk: "Кур'єр", en: "Courier" },
      areas: [
        { countries: ["UA"], steps: step("90") },
        { countries: ["PL"], steps: step("400") },
      ],
    },
    {
      kind: "pickup",
      label: { uk: "Самовивіз", en: "Pickup" },
      note: { uk: "Садова, 1" },
      areas: [{ steps: step("0") }],
    },
  ].map(({ areas, ...m }, n) => ({ id: id(n + 1), tax_class: taxClass, enabled: true, tariff: { areas }, ...m }));
  const payments = [
    { id: id(11), kind: "cod", label: { uk: "При отриманні", en: "On delivery" }, enabled: true },
    {
      id: id(12),
      kind: "invoice",
      label: { uk: "На рахунок", en: "Bank transfer" },
      instructions: { uk: "IBAN UA12 3456" },
      hold_days: 3,
      enabled: true,
    },
    { id: id(13), kind: "module", provider: "core.trial", method: "card", label: { uk: "Карткою", en: "Card" }, enabled: true },
  ];
  const rest = { terms_page: null, order_prefix: "", tax_abroad: "home", price_abroad: "price", extras: [] };
  return { ask_phone: "needed", ...rest, shippings, payments };
}
const sell = (what: object) => call("PUT", `/stores/${store}/selling`, { selling: what });

async function open(path: string) {
  await page.goto(`/admin${path}`);
  await settled(page);
}
const PHONE = { viewport: { width: 360, height: 740 }, hasTouch: true, isMobile: true };
/** Somebody with these things in the cart, on the page of the checkout. */
async function buyer(browser: Browser, things: number[], options = {}) {
  const context = await browser.newContext({ storageState: undefined, ...options });
  const mistakes = watch(context);
  const shop = await context.newPage();
  const origin = new URL(process.env.BASE_URL ?? "").origin;
  for (const n of things) {
    const form = { do: "add", variant: goods[n] ?? "", qty: "1" };
    await context.request.post("/cart", { form, headers: { origin } });
  }
  await shop.goto("/checkout");
  return { shop, mistakes };
}
const total = (shop: Page) => shop.getByRole("region", { name: "Ваше замовлення" }).locator(".all dd");
async function introduce(shop: Page, name = "Марія Гнатюк") {
  await shop.getByLabel("Ім'я та прізвище").fill(name);
  await shop.getByLabel("Телефон").fill("+380 50 111 22 33");
  await shop.getByLabel("Електронна пошта").fill("maria@example.com");
}
const place = (shop: Page) => shop.getByRole("button", { name: "Замовити" });
const thanks = (shop: Page) => shop.getByRole("heading", { level: 1, name: "Дякуємо, замовлення прийнято" });
const orders = async (q: string) => (await call("GET", `/orders?q=${encodeURIComponent(q)}`)).items;

test.describe.configure({ mode: "serial" });
test.beforeAll(async ({ playwright, baseURL, browser }) => {
  staff = await playwright.request.newContext({ baseURL, storageState: SESSION });
  const context = await browser.newContext({ storageState: SESSION });
  errors = watch(context);
  page = await context.newPage();
  // The oldest one without a domain is at the address of the shop itself.
  const stores = (await call("GET", "/stores")) as { id: string; domains: string[] }[];
  store = stores.filter((s) => !s.domains.length).sort((a, b) => (a.id < b.id ? -1 : 1))[0]?.id ?? "";
  taxClass = (await call("GET", "/taxes")).classes[0].id;
  // Promotions of the earlier tests would only confuse the sums here.
  for (const p of await call("GET", "/promotions")) {
    if (p.status !== "active") continue;
    const { version, id: _, used: __, more_codes: ___, ...promotion } = await call("GET", `/promotions/${p.id}`);
    await call("PUT", `/promotions/${p.id}`, { version, promotion: { ...promotion, status: "archived" } });
  }
  goods = [];
  for (const [name, price] of [
    ["Шарф 11", "100"],
    ["Шарф 12", "200"],
  ]) {
    const found = (await call("GET", `/products?q=${encodeURIComponent(name ?? "")}&status=active`)).items;
    const product = found.find((p: { title: string }) => p.title === name).id;
    const { version, variants } = await call("GET", `/products/${product}`);
    const cheap = variants.map((v: object) => ({ ...v, prices: { UAH: { amount: price } } }));
    await call("PATCH", `/products/${product}`, { version, changes: { variants: cheap } });
    goods.push(variants[0].id);
  }
});
test.afterAll(() => staff.dispose());
test.afterEach(() => expect(errors.splice(0)).toEqual([]));

test("the owner says how things are delivered and paid, and the checkout opens", async ({ browser }) => {
  await sell({ ...selling(), shippings: [], payments: [] });
  const { shop } = await buyer(browser, [0]);
  await shop.goto("/cart");
  await expect(shop.getByRole("link", { name: "Оформити замовлення" })).toHaveCount(0);
  await open("/orders");
  await expect(page.getByRole("link", { name: "Налаштувати доставку й оплату" })).toBeVisible();
  await open(`/selling?store=${store}`);
  await page.getByRole("button", { name: "Додати спосіб доставки" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Готово" }).click();
  await expect(dialog.locator("[aria-invalid=true]").first()).toBeFocused();
  await dialog.getByLabel("Назва", { exact: true }).fill("Укрпошта");
  await dialog.getByLabel("Ціна, UAH").fill("45,50");
  await dialog.getByRole("combobox", { name: "Країни" }).fill("Укра");
  await page.keyboard.press("Enter");
  await accessible(page, "a way of delivery");
  await dialog.getByRole("button", { name: "Готово" }).click();
  await page.getByRole("button", { name: "Додати спосіб оплати" }).click();
  await dialog.getByLabel("Назва", { exact: true }).fill("Готівкою");
  await dialog.getByRole("button", { name: "Готово" }).click();
  await expect(dialog).toHaveCount(0);
  await accessible(page, "delivery and payments");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await noted(page, "Доставку й оплату збережено");
  await expect(page.getByRole("listitem").filter({ hasText: "Укрпошта" })).toContainText("45,50");

  await shop.reload();
  await shop.getByRole("link", { name: "Оформити замовлення" }).click();
  await expect(shop.getByRole("heading", { level: 1, name: "Оформлення замовлення" })).toBeVisible();
  await expect(total(shop)).toHaveText("145,50 ₴");
  await sell(selling());
});

test("a customer orders with the keyboard", async ({ browser }) => {
  const { shop, mistakes } = await buyer(browser, [0, 1]);
  await expect(total(shop)).toHaveText("360 ₴");
  await accessible(shop, "the checkout");
  // Everything that is missing is said at once, next to its field and above all of them.
  await place(shop).press("Enter");
  const alert = shop.getByRole("alert");
  await expect(alert.getByRole("listitem")).toHaveText([
    "Ім'я та прізвище: заповніть це поле",
    "Телефон: заповніть це поле",
    "Електронна пошта: заповніть це поле",
    "Місто: заповніть це поле",
    "Відділення або поштомат: заповніть це поле",
  ]);
  await accessible(shop, "the checkout with mistakes");
  await expect(alert.getByRole("link").first()).toBeFocused();
  await shop.keyboard.press("Enter");
  await expect(shop.getByLabel("Ім'я та прізвище")).toBeFocused();
  await shop.keyboard.type("Марія Гнатюк");
  await expect(alert.getByRole("listitem")).toHaveCount(4);
  await shop.keyboard.press("Tab");
  await shop.keyboard.type("+380 50 111 22 33");
  await shop.keyboard.press("Tab");
  await shop.keyboard.type("maria@example.com");
  // Another way asks for other things, and the new sum is read aloud.
  await shop.getByRole("radio", { name: /^Пошта/ }).focus();
  await shop.keyboard.press("ArrowDown");
  await expect(shop.getByLabel("Вулиця, будинок, квартира")).toBeVisible();
  await expect(shop.getByRole("radio", { name: /^Кур'єр/ })).toBeFocused();
  await expect(total(shop)).toHaveText("390 ₴");
  await expect(shop.locator("[data-hear=total]")).toHaveText("Разом 390 ₴");
  await shop.getByLabel("Місто").fill("Одеса");
  await shop.getByLabel("Вулиця, будинок, квартира").fill("Дерибасівська, 1");
  // Enter in a field counts again, and does not order by chance.
  await shop.keyboard.press("Enter");
  await expect(shop.getByRole("heading", { level: 1, name: "Оформлення замовлення" })).toBeVisible();
  await expect(shop.getByLabel("Місто")).toHaveValue("Одеса");
  await expect(alert).toHaveCount(0);
  await place(shop).press("Enter");
  await expect(thanks(shop)).toBeVisible();
  await expect(shop.getByText("Дерибасівська, 1")).toBeVisible();
  await expect(total(shop)).toHaveText("390 ₴");
  await accessible(shop, "the page of an order");
  await expect(shop.getByRole("banner").getByRole("link", { name: "Кошик порожній" })).toBeVisible();
  const [order] = await orders("maria@example.com");
  expect([order.total_minor, order.payment_status, order.fulfillment_status]).toEqual([39000, "unpaid", "unfulfilled"]);
  expect(mistakes).toEqual([]);
});

test("everything works without scripts, on a phone", async ({ browser }) => {
  const { shop } = await buyer(browser, [0], { ...PHONE, javaScriptEnabled: false });
  await fits(shop, "the checkout");
  await introduce(shop, "Без скриптів");
  await shop.getByRole("radio", { name: /^Самовивіз/ }).check();
  await shop.getByRole("radio", { name: /^На рахунок/ }).check();
  // Nobody has counted it again, so the sum on the page is an old one, and the shop shows the right one first.
  await place(shop).click();
  await expect(shop.locator(".said")).toHaveText("Сума змінилася. Перевірте й натисніть «Замовити» ще раз.");
  await expect(total(shop)).toHaveText("100 ₴");
  await expect(shop.getByLabel("Місто")).toHaveCount(0);
  await expect(shop.getByLabel("Ім'я та прізвище")).toHaveValue("Без скриптів");
  await place(shop).click();
  await expect(thanks(shop)).toBeVisible();
  await expect(shop.getByText("IBAN UA12 3456")).toBeVisible();
  await fits(shop, "the page of an order");
  const address = shop.url();
  // Whoever has the link sees the order, and the button «back» does not order once more.
  await shop.goBack();
  await shop.goto("/checkout");
  expect(shop.url()).toMatch(/\/cart$/);
  await shop.goto(address.replace("/checkout/", "/en/checkout/"));
  await expect(shop.getByRole("heading", { level: 1, name: "Thank you, we have your order" })).toBeVisible();
});

test("another country costs another sum and asks for other things", async ({ browser }) => {
  const { shop, mistakes } = await buyer(browser, [0]);
  await introduce(shop);
  await shop.getByLabel("Місто").fill("Варшава");
  await shop.getByLabel("Країна").selectOption({ label: "Польща" });
  await expect(total(shop)).toHaveText("500 ₴");
  await expect(shop.getByRole("radio", { name: /^Пошта/ })).toHaveCount(0);
  await expect(shop.getByLabel("Місто")).toHaveValue("Варшава");
  await shop.getByLabel("Вулиця, будинок, квартира").fill("Złota 1");
  await place(shop).click();
  await expect(shop.getByRole("alert").getByRole("listitem")).toHaveText(["Поштовий індекс: заповніть це поле"]);
  await shop.getByLabel("Поштовий індекс").fill("00-950");
  await place(shop).click();
  await expect(thanks(shop)).toBeVisible();
  await expect(shop.getByText("00-950, Варшава")).toBeVisible();
  expect(mistakes).toEqual([]);
});

test("a slow answer neither loses what is typed nor orders for another sum", async ({ browser }) => {
  const { shop } = await buyer(browser, [0]);
  await introduce(shop);
  await shop.getByLabel("Відділення").fill("7");
  // The shop answers late, and the customer goes on typing.
  await shop.route("**/checkout", async (route) => {
    if (route.request().method() === "POST" && route.request().postData()?.includes("do=count")) {
      await new Promise((done) => setTimeout(done, 1200));
    }
    await route.continue();
  });
  await shop.getByRole("radio", { name: /^Кур'єр/ }).check();
  await shop.getByLabel("Місто").pressSequentially("Львів");
  await expect(shop.getByLabel("Вулиця, будинок, квартира")).toBeVisible();
  await expect(shop.getByLabel("Місто")).toHaveValue("Львів");
  await expect(shop.getByLabel("Місто")).toBeFocused();
  await expect(total(shop)).toHaveText("190 ₴");
  // The button is pressed while a cheaper way is being counted: the new sum is shown, and only then can it be ordered.
  const before = (await orders("maria@example.com")).length;
  await shop.getByRole("radio", { name: /^Самовивіз/ }).check();
  await place(shop).click();
  await expect(total(shop)).toHaveText("100 ₴");
  await expect(shop.locator(".said")).toContainText("100 ₴");
  expect((await orders("maria@example.com")).length).toBe(before);
  await place(shop).dblclick();
  await expect(thanks(shop)).toBeVisible();
  expect((await orders("maria@example.com")).length).toBe(before + 1);
});

test("the owner changes the price while somebody is ordering", async ({ browser }) => {
  const { shop } = await buyer(browser, [0]);
  await introduce(shop);
  await shop.getByLabel("Місто").fill("Київ");
  await shop.getByLabel("Відділення").fill("12");
  await sell(selling("75"));
  await place(shop).click();
  await expect(shop.locator(".said")).toHaveText("Сума змінилася. Перевірте й натисніть «Замовити» ще раз.");
  await expect(total(shop)).toHaveText("175 ₴");
  await place(shop).click();
  await expect(thanks(shop)).toBeVisible();
  await sell(selling());
});

test("the last one is sold to whoever is first", async ({ browser }) => {
  // One more lies there for the order that has been made with the keyboard: it waits for it since then.
  await call("PUT", `/variants/${goods[1]}/stock`, { on_hand: "2" });
  const [one, two] = [await buyer(browser, [1]), await buyer(browser, [1])];
  for (const { shop } of [one, two]) {
    await introduce(shop);
    await shop.getByRole("radio", { name: /^Самовивіз/ }).check();
    await expect(total(shop)).toHaveText("200 ₴");
  }
  await place(one.shop).click();
  await expect(thanks(one.shop)).toBeVisible();
  await place(two.shop).click();
  await expect(two.shop.getByRole("heading", { level: 1, name: "Кошик" })).toBeVisible();
  await expect(two.shop.locator(".said")).toHaveText("Щось змінилося, поки ви оформлювали. Гляньте на кошик.");
  await expect(two.shop.getByText("Закінчилося. Приберіть, щоб оформити решту.")).toBeVisible();
  await expect(two.shop.getByRole("link", { name: "Оформити замовлення" })).toHaveCount(0);
});

test("a postcode that changes the price is asked for first", async ({ browser }) => {
  const far = { countries: ["UA"], postcodes: ["88*"], steps: step("300") };
  const closed = { countries: ["UA"], postcodes: ["95*"], closed: true };
  const now = selling();
  now.shippings = now.shippings.slice(0, 1).map((m) => ({
    ...m,
    tariff: { areas: [...m.tariff.areas, far, closed] as typeof m.tariff.areas },
  }));
  await sell(now);
  const { shop } = await buyer(browser, [0]);
  await introduce(shop);
  await shop.getByLabel("Місто").fill("Ужгород");
  await shop.getByLabel("Відділення").fill("1");
  await place(shop).click();
  await expect(shop.getByRole("alert").getByRole("listitem")).toHaveText(["Поштовий індекс: заповніть це поле"]);
  const code = shop.getByLabel("Поштовий індекс");
  await code.fill("95000");
  await code.press("Tab");
  await expect(shop.getByText("туди ми поки не доставляємо")).toBeVisible();
  await expect(shop.getByLabel("Місто")).toHaveCount(0);
  await accessible(shop, "a place where nobody goes");
  await code.fill("88000");
  await code.press("Tab");
  await expect(total(shop)).toHaveText("400 ₴");
  await expect(shop.getByLabel("Місто")).toHaveValue("Ужгород");
  await place(shop).click();
  await expect(thanks(shop)).toBeVisible();
  await sell(selling());
});

test("the owner sends an order in two parcels and gets the money", async ({ browser }) => {
  await call("PUT", `/variants/${goods[1]}/stock`, { on_hand: "9" });
  const level = async () => (await call("GET", "/stock?q=%D0%A8%D0%B0%D1%80%D1%84%2012")).items[0];
  const before = await level();
  const { shop } = await buyer(browser, [0, 1, 1]);
  await introduce(shop, "Ганна Шевчук");
  await shop.getByLabel("Місто").fill("Полтава");
  await shop.getByLabel("Відділення").fill("3");
  await place(shop).click();
  await expect(thanks(shop)).toBeVisible();

  await open("/orders");
  await accessible(page, "the list of orders");
  await page.getByRole("link", { name: /^Відправити/ }).click();
  await page.getByPlaceholder("Номер, ім'я, пошта або телефон").fill("ганна");
  await expect(page.getByRole("row")).toHaveCount(2);
  await page.getByRole("row", { name: /Ганна Шевчук/ }).getByRole("link").click();
  await settled(page);
  await expect(page.locator("address").getByText("Полтава")).toBeVisible();
  await accessible(page, "an order");

  const dialog = page.getByRole("dialog");
  await page.getByRole("button", { name: "Відправити", exact: true }).click();
  await dialog.getByLabel("Скільки: Шарф 11").fill("0");
  await dialog.getByLabel("Скільки: Шарф 12").fill("3");
  await dialog.getByRole("button", { name: "Відправити" }).click();
  await expect(dialog.getByText("Лишилося 2.")).toBeVisible();
  await dialog.getByLabel("Скільки: Шарф 12").fill("2");
  await dialog.getByLabel("Номер посилки").fill("590001");
  await accessible(page, "what is sent");
  await dialog.getByRole("button", { name: "Відправити" }).click();
  await noted(page, "Відправлення записано");
  await expect(page.getByText("Відправлено частину").first()).toBeVisible();
  const after = await level();
  expect([after.on_hand, Number(after.reserved)]).toEqual(["7", Number(before.reserved)]);
  await shop.reload();
  await expect(shop.getByRole("heading", { level: 1, name: "Замовлення в дорозі" })).toBeVisible();
  await expect(shop.getByText("590001")).toBeVisible();

  await page.getByRole("button", { name: "Відправити", exact: true }).click();
  await dialog.getByRole("button", { name: "Відправити" }).click();
  await noted(page, "Відправлення записано");
  await page.getByRole("button", { name: "Оплату отримано" }).click();
  await dialog.getByRole("button", { name: "Оплату отримано" }).click();
  await noted(page, "Оплату записано");
  await expect(page.getByText("Виконано").first()).toBeVisible();
  // A word between colleagues stays between them.
  await page.getByLabel("Нова нотатка").fill("Просила не дзвонити");
  await page.getByRole("button", { name: "Зберегти для себе" }).click();
  await noted(page, "Нотатку збережено");
  await shop.reload();
  await expect(shop.getByRole("heading", { level: 1, name: "Замовлення виконано" })).toBeVisible();
  await expect(shop.getByText("Просила не дзвонити")).toHaveCount(0);
});

/** On the page of the bank, that only pretends. */
async function toBank(shop: Page, name: string) {
  await introduce(shop, name);
  await shop.getByRole("radio", { name: "Самовивіз" }).check();
  await expect(total(shop)).toHaveText("100 ₴");
  await shop.getByRole("radio", { name: "Карткою" }).check();
  await place(shop).click();
  await expect(shop.getByRole("heading", { level: 1, name: "Пробна оплата" })).toBeVisible();
}
const unpaid = (shop: Page) => shop.getByRole("heading", { level: 1, name: "Лишилось оплатити" });

test("a card: going back, a refusal, and the money", async ({ browser }) => {
  const { shop, mistakes } = await buyer(browser, [0]);
  await toBank(shop, "Карта Картківна");
  await accessible(shop);
  expect(await orders("Карта")).toMatchObject([{ payment_status: "unpaid", awaits_money: true }]);
  // «Back» at the bank shows the order, and the button leads there again.
  await shop.goBack();
  await expect(unpaid(shop)).toBeVisible();
  await accessible(shop);
  await shop.getByRole("button", { name: "Оплатити" }).click();
  await shop.getByRole("button", { name: "Банк відмовив" }).click();
  await expect(unpaid(shop)).toBeVisible();
  // The sign next to the cart still shows what is being bought, and the cart leads to the order too.
  await shop.goto("/cart");
  await expect(unpaid(shop)).toBeVisible();
  await shop.getByRole("button", { name: "Оплатити" }).click();
  await shop.getByRole("button", { name: /^Оплатити 100/ }).click();
  await expect(thanks(shop)).toBeVisible();
  await expect(shop.getByText("Отримали оплату 100 ₴")).toBeVisible();
  await accessible(shop);
  await shop.goto("/cart");
  await expect(shop.getByRole("heading", { level: 1, name: "Кошик" })).toBeVisible();
  expect(await orders("Карта")).toMatchObject([{ payment_status: "paid", awaits_money: false, test: true }]);
  expect(mistakes).toEqual([]);
});

test("without scripts somebody changes their mind and then pays", async ({ browser }) => {
  const { shop } = await buyer(browser, [0], { ...PHONE, javaScriptEnabled: false });
  await introduce(shop, "Безскриптна Оля");
  await shop.getByRole("radio", { name: "Самовивіз" }).check();
  await shop.getByRole("radio", { name: "Карткою" }).check();
  // The first press shows the new sum, as without scripts it always does.
  await place(shop).click();
  await place(shop).click();
  await shop.getByRole("link", { name: "Вийти, не заплативши" }).click();
  await expect(unpaid(shop)).toBeVisible();
  await fits(shop);
  await shop.getByRole("button", { name: "Змінити замовлення" }).click();
  await expect(shop.getByLabel("Ім'я та прізвище")).toHaveValue("Безскриптна Оля");
  await place(shop).click();
  await shop.getByRole("button", { name: /^Оплатити 100/ }).click();
  await expect(thanks(shop)).toBeVisible();
  const both = await orders("Безскриптна");
  expect(both.map((o: { state: string; payment_status: string }) => [o.state, o.payment_status])).toEqual([
    ["open", "paid"],
    ["cancelled", "unpaid"],
  ]);
});

test("the page waits for a bank that thinks", async ({ browser }) => {
  const { shop } = await buyer(browser, [0]);
  await toBank(shop, "Довга Думка");
  await shop.getByRole("button", { name: "Гроші прийдуть згодом" }).click();
  await expect(shop.getByRole("heading", { name: "Банк обробляє оплату" })).toBeVisible();
  // Nobody touches anything.
  await expect(shop.getByText("Отримали оплату 100 ₴")).toBeVisible({ timeout: 40_000 });
});

test("the owner chooses who takes cards, and gives money back", async ({ browser }) => {
  // A store begins without cards, and the trial is the only one who can take them here.
  const { version, ...now } = await call("GET", `/stores/${store}/selling`);
  await call("PUT", `/stores/${store}/selling`, { version, selling: { ...now, payments: now.payments.slice(0, 2) } });
  await open(`/selling?store=${store}`);
  await page.getByRole("button", { name: "Додати спосіб оплати" }).click();
  let dialog = page.getByRole("dialog");
  await dialog.getByLabel("Коли покупець платить").selectOption({ label: "Карткою онлайн" });
  await dialog.getByLabel("Хто приймає гроші").selectOption({ label: "Пробна оплата — Без справжніх грошей" });
  await expect(dialog.getByText("Вимкніть цей спосіб перед відкриттям магазину")).toBeVisible();
  await dialog.getByLabel("Назва").fill("Карткою");
  await dialog.getByLabel("Скільки чекати на оплату, хвилин").fill("20");
  await dialog.getByRole("button", { name: "Готово" }).click();
  await expect(dialog.getByLabel("Скільки чекати на оплату, хвилин")).toHaveAttribute("aria-invalid", "true");
  await dialog.getByLabel("Скільки чекати на оплату, хвилин").fill("45");
  await accessible(page, "a way to pay by card");
  await dialog.getByRole("button", { name: "Готово" }).click();
  await page.getByRole("button", { name: "Зберегти" }).click();
  await settled(page);

  const { shop } = await buyer(browser, [1]);
  await introduce(shop, "Повернена Ганна");
  await shop.getByRole("radio", { name: "Кур'єр" }).check();
  await shop.getByLabel("Місто").fill("Київ");
  await shop.getByLabel("Вулиця").fill("Садова, 1");
  await expect(total(shop)).toHaveText("290 ₴");
  await shop.getByRole("radio", { name: "Карткою" }).check();
  await place(shop).click();
  await expect(shop.getByRole("heading", { level: 1, name: "Пробна оплата" })).toBeVisible();
  const [{ id: order }] = await orders("повернена");
  await open(`/orders/${order}`);
  await expect(page.getByText(/Покупець пішов платити\. Листів ще ніхто не отримав; якщо не заплатить до/)).toBeVisible();
  await accessible(page, "an order that waits for its money");
  await shop.getByRole("button", { name: /^Оплатити 290/ }).click();
  await expect(thanks(shop)).toBeVisible();
  // The page of the owner learns it without being touched.
  await expect(page.getByText("Отримано оплату")).toBeVisible({ timeout: 20_000 });

  await page.getByRole("button", { name: "Повернути гроші" }).click();
  dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Без доставки" }).click();
  await expect(dialog.getByLabel("Скільки повернути, UAH")).toHaveValue("200,00");
  await dialog.getByLabel("Скільки повернути, UAH").fill("300");
  await dialog.getByRole("button", { name: "Повернути", exact: true }).click();
  await expect(dialog.getByText("Лишилося 290 грн.")).toBeVisible();
  await dialog.getByLabel("Скільки повернути, UAH").fill("40,50");
  await dialog.getByLabel("Причина").fill("Подряпина");
  await accessible(page, "giving money back");
  await dialog.getByRole("button", { name: "Повернути", exact: true }).click();
  await noted(page, "Повернення запрошено");
  await expect(page.getByText(/^Гроші повернуто: 40,50/)).toBeVisible({ timeout: 20_000 });
  await shop.reload();
  await expect(shop.getByText("Повернули 40,50 ₴")).toBeVisible();

  // The rest goes back together with the order.
  await page.getByRole("button", { name: "Скасувати", exact: true }).click();
  dialog = page.getByRole("dialog");
  await expect(dialog.getByLabel(/^Повернути покупцеві 249,50/)).toBeChecked();
  await dialog.getByRole("button", { name: "Скасувати замовлення" }).click();
  await noted(page, "Замовлення скасовано");
  await expect(page.getByText(/^Гроші повернуто: 249,50/)).toBeVisible({ timeout: 20_000 });
  expect(await orders("повернена")).toMatchObject([{ state: "cancelled", payment_status: "refunded", test: true }]);
  expect(errors).toEqual([]);
});

test("a module sends the customer to its bank with a form", async ({ browser }) => {
  const origin = new URL(process.env.BASE_URL ?? "").origin;
  await call("POST", "/auth/confirm", { password: OWNER.password });
  const file = { name: "bank.rcm", mimeType: "application/zip", buffer: readFileSync(module("bank.rcm")) };
  const multipart = { file, accept: "send_to:bank.example.com", allow_unsigned: "true" };
  const r = await staff.post(`${API}/modules`, { multipart, headers: { origin } });
  const said = await r.text();
  // Already there when the tests are repeated on the same shop.
  expect(r.ok() || said.includes("not_newer"), said).toBe(true);
  const of = (all: { id: string; trouble: string | null }[]) => all.find((p) => p.id === "test.bank");
  await expect.poll(async () => of(await call("GET", `/stores/${store}/payment-providers`))?.trouble).toBeNull();
  const { version, ...now } = await call("GET", `/stores/${store}/selling`);
  const bank = { id: id(14), kind: "module", provider: "test.bank", method: "card", label: { uk: "Банк", en: "Bank" }, enabled: true };
  await call("PUT", `/stores/${store}/selling`, { version, selling: { ...now, payments: [bank, ...now.payments.slice(0, 2)] } });

  const { shop, mistakes } = await buyer(browser, [0]);
  let sent: URLSearchParams | undefined;
  await shop.route("https://bank.example.com/**", (route) => {
    sent = new URLSearchParams(route.request().postData() ?? "");
    return route.fulfill({ contentType: "text/html; charset=utf-8", body: "<title>x</title><h1>Банк</h1>" });
  });
  await introduce(shop, "Банкова Люда");
  await shop.getByRole("radio", { name: "Самовивіз" }).check();
  await expect(total(shop)).toHaveText("100 ₴");
  await expect(shop.getByRole("radio", { name: "Банк" })).toBeChecked();
  await place(shop).click();
  await expect(shop.getByRole("heading", { level: 1, name: "Банк" })).toBeVisible();
  expect(Object.fromEntries(sent ?? [])).toMatchObject({
    sum: "10000 UAH",
    language: "uk",
    news: `${origin}/hooks/test.bank/${store}`,
    html: '"><script>alert(1)</script>',
  });
  // Going back does not throw them out again, and the button does.
  await shop.goBack();
  await expect(unpaid(shop)).toBeVisible();
  const order = shop.url();
  await shop.getByRole("button", { name: "Оплатити" }).click();
  await expect(shop.getByRole("heading", { level: 1, name: "Банк" })).toBeVisible();
  expect(mistakes).toEqual([]);
  // The address that the bank sends people back to shows nobody's name.
  const stranger = await browser.newContext();
  const back = await stranger.newPage();
  await back.goto(sent?.get("back") ?? "");
  await expect(back.getByRole("heading", { level: 1, name: "Лишилось оплатити" })).toBeVisible();
  await expect(back.getByText("Банкова Люда")).toHaveCount(0);
  // Without scripts there is a button on the way.
  const plain = await stranger.newPage();
  await plain.route("**/theme/*.js", (route) => route.abort());
  await plain.goto(`${order}?pay`);
  await expect(plain.getByRole("heading", { level: 1, name: "Переходимо до оплати…" })).toBeVisible();
  await accessible(plain, "on the way to the bank");
  await expect(plain.getByRole("button", { name: "Перейти до оплати" })).toBeVisible();
  await sell(selling());
});

test("a cancelled order gives its goods back, and is worked with on a phone", async ({ browser }) => {
  const reserved = async () => Number((await call("GET", "/stock?q=%D0%A8%D0%B0%D1%80%D1%84%2012")).items[0].reserved);
  const before = await reserved();
  const { shop } = await buyer(browser, [1]);
  await introduce(shop, "Петро Лисенко");
  await shop.getByRole("radio", { name: /^Самовивіз/ }).check();
  await expect(total(shop)).toHaveText("200 ₴");
  await place(shop).click();
  await expect(thanks(shop)).toBeVisible();
  expect(await reserved()).toBe(before + 1);

  const context = await browser.newContext({ storageState: SESSION, ...PHONE });
  const phone = await context.newPage();
  await phone.goto("/admin/orders");
  await settled(phone);
  await fits(phone, "the list of orders");
  const [{ number }] = await orders("петро");
  await phone.getByRole("link", { name: number, exact: true }).click();
  await settled(phone);
  await fits(phone, "an order");
  await accessible(phone, "an order on a phone");
  await phone.getByRole("button", { name: "Скасувати", exact: true }).click();
  const dialog = phone.getByRole("dialog");
  await dialog.getByLabel("Причина").fill("Покупець передумав");
  await dialog.getByRole("button", { name: "Скасувати замовлення" }).click();
  await noted(phone, "Замовлення скасовано");
  expect(await reserved()).toBe(before);
  await shop.reload();
  await expect(shop.getByRole("heading", { level: 1, name: "Замовлення скасовано" })).toBeVisible();
  await expect(shop.getByText("Покупець передумав")).toBeVisible();
});

test("two people work with the same things, and neither undoes the other", async ({ browser }) => {
  await sell(selling());
  // Time goes faster for this page: it reads everything again by itself after a while.
  const mine = await page.context().newPage();
  await mine.clock.install();
  await mine.goto(`/admin/selling?store=${store}`);
  await settled(mine);
  const dialog = mine.getByRole("dialog");
  await mine.getByRole("listitem").filter({ hasText: "Кур'єр" }).getByRole("button", { name: "Змінити" }).click();
  await dialog.getByLabel("Назва", { exact: true }).fill("Кур'єр до дверей");
  // Somebody else takes off the one before it and makes this one dearer.
  const theirs = selling();
  theirs.shippings.splice(0, 1);
  theirs.shippings[0] = { ...theirs.shippings[0], tariff: { areas: [{ countries: ["UA"], steps: step("95") }] } } as never;
  await sell(theirs);
  const again = mine.waitForResponse((r) => r.url().endsWith("/selling") && r.request().method() === "GET");
  await mine.clock.fastForward(11_000);
  await mine.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
  await again;
  await dialog.getByRole("button", { name: "Готово" }).click();
  await mine.getByRole("button", { name: "Зберегти" }).click();
  await mine.getByRole("button", { name: "Накласти мої зміни поверх" }).click();
  await mine.getByRole("button", { name: "Зберегти" }).click();
  await noted(mine, "Доставку й оплату збережено");
  const { shippings } = await call("GET", `/stores/${store}/selling`);
  expect(shippings.map((m: { label: { uk: string } }) => m.label.uk)).toEqual(["Кур'єр до дверей", "Самовивіз"]);
  expect(shippings[0].tariff.areas[0].steps[0].amounts.UAH).toBe("95");
  await sell(selling());
  await mine.close();

  const { shop } = await buyer(browser, [0]);
  await introduce(shop, "Олег Романюк");
  await shop.getByRole("radio", { name: /^Самовивіз/ }).check();
  await expect(total(shop)).toHaveText("100 ₴");
  await place(shop).click();
  await expect(thanks(shop)).toBeVisible();
  const [{ id: order }] = await orders("романюк");
  const now = () => call("GET", `/orders/${order}`);
  const paid = async () => (await now()).payments[0].captured_minor;
  const pay = page.getByRole("dialog");
  await open(`/orders/${order}`);
  await page.getByRole("button", { name: "Оплату отримано" }).click();
  await pay.getByLabel("Скільки отримано").fill("40");
  await call("POST", `/orders/${order}/pay`, { version: (await now()).version, amount: "40", note: "", notify: false });
  // The page shows it behind the dialog, and the same money is still not written down twice.
  await expect(page.getByText("Оплачено частину").first()).toBeAttached();
  await pay.getByRole("button", { name: "Оплату отримано" }).click();
  await expect(pay.getByText("замовлення хтось змінив")).toBeVisible();
  expect(await paid()).toBe(4000);
  await pay.getByRole("button", { name: "Оплату отримано" }).click();
  await noted(page, "Оплату записано");
  expect(await paid()).toBe(8000);
  await page.getByRole("button", { name: "Оплату отримано" }).click();
  await call("POST", `/orders/${order}/cancel`, { version: (await now()).version, reason: "", notify: false });
  await expect(page.getByText("Скасовано").first()).toBeAttached();
  await pay.getByRole("button", { name: "Оплату отримано" }).click();
  await expect(page.getByText("цю дію вже виконати не можна")).toBeVisible();
  await expect(pay).toHaveCount(0);

  // The next note is begun while the first one is on its way.
  await page.route("**/notes", async (r) => {
    await new Promise((done) => setTimeout(done, 700));
    await r.continue();
  });
  const note = page.getByLabel("Нова нотатка");
  await note.fill("Перша");
  await page.getByRole("button", { name: "Зберегти для себе" }).click();
  await note.fill("Друга");
  await noted(page, "Нотатку збережено");
  await expect(note).toHaveValue("Друга");
  await note.fill("");
  await page.unroute("**/notes");
});
