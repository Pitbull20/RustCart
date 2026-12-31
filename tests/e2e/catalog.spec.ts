import { readFileSync } from "node:fs";
import { type BrowserContext, expect, type Locator, type Page, test } from "@playwright/test";
import { accessible, fits, MANAGER, OWNER, SESSION, settled, signIn, watch } from "./helpers";

// The second half of the story: `shop.spec.ts` has made the owner and two stores, here the owner fills them.
test.describe.configure({ mode: "serial" });

let context: BrowserContext;
let page: Page;
let errors: string[];
const toast = (text: string) => page.locator("[aria-live=polite]").getByText(text).last();
const main = () => page.getByRole("main");
const save = () => page.getByRole("button", { name: "Зберегти", exact: true }).click();
const dialog = () => page.getByRole("dialog");
/** The way to a section through the menu, as people go. */
const open = async (section: string) => {
  await page.getByRole("navigation", { name: "Головне меню" }).getByRole("link", { name: section, exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: section })).toBeVisible();
};
/** One of the choices of a field that is typed into. */
const choose = async (field: Locator, text: string) => {
  await field.fill(text);
  await page.keyboard.press("Enter");
};
/** The server's own answer, for checking what has really been saved. */
const api = async <T>(path: string): Promise<T> => (await context.request.get(`/api/admin/v1${path}`)).json();

test.beforeAll(async ({ browser }) => {
  context = await browser.newContext({ storageState: SESSION });
  errors = watch(context);
  page = await context.newPage();
  await page.goto("/admin/");
});
test.afterEach(() => {
  expect(errors.splice(0), "errors in the console").toEqual([]);
});
test.afterAll(async () => {
  await context.storageState({ path: SESSION });
  await context.close();
});

test("a name and a price are enough for a product", async () => {
  await open("Товари");
  await expect(page.getByRole("heading", { name: "Товарів ще немає" })).toBeVisible();
  await page.getByRole("link", { name: "Додати товар" }).click();
  await save();
  await expect(page.getByLabel("Назва", { exact: true })).toBeFocused();
  await expect(page.getByLabel("Назва", { exact: true })).toHaveAccessibleDescription(/Заповніть це поле/);
  await page.getByLabel("Назва", { exact: true }).fill("Чай чорний цейлонський");
  await page.getByLabel("Ціна, UAH", { exact: true }).fill("сто");
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Ціна, UAH", { exact: true })).toHaveAccessibleDescription(/Введіть число/);
  await page.getByLabel("Ціна, UAH", { exact: true }).fill("149,90");
  await page.keyboard.press("Enter");
  await expect(toast("Товар створено")).toBeVisible();
  await expect(page.getByRole("heading", { level: 1, name: "Чай чорний цейлонський" })).toBeVisible();
  await expect(page.getByLabel("Артикул")).toHaveValue(/^\d+$/);
  await expect(page.getByLabel("Ціна, UAH", { exact: true })).toHaveValue("149,90");

  await page.getByLabel("Стара ціна, UAH").fill("120");
  await save();
  await expect(page.getByLabel("Стара ціна, UAH")).toHaveAccessibleDescription(/Стара ціна має бути вищою/);
  await page.getByLabel("Стара ціна, UAH").fill("180");
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  await expect(page.getByText("Усе збережено")).toBeVisible();
});

test("one more language and one more currency for the store", async () => {
  await open("Магазини");
  await main().getByRole("link", { name: "Кава й чай" }).click();
  await choose(page.getByRole("combobox", { name: "Додати мову" }), "англ");
  await choose(page.getByRole("combobox", { name: "Додати валюту" }), "eur");
  await expect(page.getByRole("list", { name: "Мови" }).getByRole("listitem")).toHaveCount(2);
  // The main ones stay.
  await expect(page.getByRole("list", { name: "Валюти" }).getByRole("button")).toHaveCount(1);
  await save();
  await expect(toast("Магазин збережено")).toBeVisible();
  await open("Товари");
  await page.getByRole("link", { name: "Чай чорний цейлонський" }).click();
  await expect(page.getByLabel("Ціна, EUR", { exact: true })).toBeVisible();
  await page
    .getByRole("button", { name: /Англійська/i })
    .first()
    .click();
  await expect(page.getByLabel("Назва", { exact: true })).toHaveValue("");
  await page.getByLabel("Короткий опис").fill("Strong and fragrant");
  // A mistake is in the language that is not shown now: the form opens it.
  await page
    .getByRole("button", { name: /Українська/i })
    .first()
    .click();
  await save();
  await expect(page.getByLabel("Назва", { exact: true })).toBeFocused();
  await expect(page.getByRole("button", { name: /Англійська.*помилка/i }).first()).toHaveAttribute("aria-pressed", "true");
  await page.getByLabel("Назва", { exact: true }).fill("Ceylon black tea");
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
});

test("categories are moved from the keyboard", async () => {
  await open("Категорії");
  for (const name of ["Одяг", "Напої", "Подарунки"]) {
    await page.getByRole("link", { name: "Додати категорію" }).click();
    await page.getByLabel("Назва", { exact: true }).fill(name);
    await page.getByRole("button", { name: "Додати категорію" }).click();
    await expect(toast("Категорію створено")).toBeVisible();
    await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
    await page.getByRole("link", { name: "Категорії", exact: true }).last().click();
  }
  const tree = page.getByRole("tree", { name: "Категорії" });
  const line = (name: string) => tree.getByRole("treeitem", { name: new RegExp(name) });
  const order = () => tree.getByRole("treeitem").getByRole("link").allTextContents();
  expect(await order()).toEqual(["Одяг", "Напої", "Подарунки"]);

  // Gifts go up, and then into drinks.
  await line("Подарунки").focus();
  await page.keyboard.press("Space");
  await expect(page.getByRole("status").filter({ hasText: "«Подарунки» взято" })).toHaveCount(1);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("ArrowUp");
  expect(await order()).toEqual(["Подарунки", "Одяг", "Напої"]);
  await page.keyboard.press("Escape");
  expect(await order()).toEqual(["Одяг", "Напої", "Подарунки"]);
  await page.keyboard.press("Space");
  await page.keyboard.press("ArrowRight");
  await expect(line("Подарунки")).toHaveAttribute("aria-level", "2");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("status").filter({ hasText: "Категорію переміщено" })).toHaveCount(1);
  await expect(line("Подарунки")).toBeFocused();
  await page.reload();
  await expect(line("Напої")).toHaveAttribute("aria-expanded", "false");
  await line("Напої").focus();
  await page.keyboard.press("ArrowRight");
  await expect(line("Подарунки")).toHaveAttribute("aria-level", "2");

  // With the mouse: clothes go below drinks.
  const from = await line("Одяг").getByTitle("Перемістити: Одяг").boundingBox();
  const to = await line("Подарунки").boundingBox();
  if (!from || !to) throw new Error("the tree is not on the screen");
  await page.mouse.move(from.x + 5, from.y + 5);
  await page.mouse.down();
  await page.mouse.move(from.x + 5, to.y + to.height - 5, { steps: 10 });
  await expect(tree.getByRole("treeitem").last()).toContainText("Одяг");
  await page.mouse.up();
  await expect(page.getByRole("status").filter({ hasText: "Категорію переміщено" })).toHaveCount(1);
  await page.reload();
  await expect(line("Одяг")).toHaveAttribute("aria-posinset", "2");
  await accessible(page, "the tree");
});

test("a product with two options, pictures and prices of variants", async () => {
  await open("Товари");
  await page.getByRole("link", { name: "Додати товар" }).click();
  await page.getByLabel("Назва", { exact: true }).fill("Футболка бавовняна");
  await page.getByLabel("Ціна, UAH", { exact: true }).fill("450");
  const png = (width: number) => page.screenshot({ clip: { x: 0, y: 0, width, height: 300 } });
  await page.getByLabel("виберіть файли").setInputFiles([
    { name: "біла.png", mimeType: "image/png", buffer: await png(200) },
    { name: "чорна.png", mimeType: "image/png", buffer: await png(300) },
  ]);
  const pictures = page.getByRole("list", { name: "Фото" }).getByRole("listitem");
  await expect(pictures).toHaveCount(2);
  const [first, second] = await Promise.all([0, 1].map((n) => pictures.nth(n).getAttribute("data-key")));
  await page.getByRole("button", { name: "Перемістити: Фото 1" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(pictures.first()).toHaveAttribute("data-key", second ?? "");
  // The focus has gone together with the picture.
  await expect(page.getByRole("button", { name: "Перемістити: Фото 2" })).toBeFocused();

  await page.getByRole("button", { name: "Додати варіанти" }).click();
  await choose(dialog().getByRole("combobox", { name: "Чим різняться" }), "Розмір");
  await choose(dialog().getByRole("combobox", { name: "Розмір: значення" }), "S, M, L");
  await expect(dialog().getByText("Вийде 3 варіанти, із них 2 нові.")).toBeVisible();
  await choose(dialog().getByRole("combobox", { name: "Додати ще щось" }), "Колір");
  await choose(dialog().getByRole("combobox", { name: "Колір: значення" }), "Білий, Чорний");
  await expect(dialog().getByText("Вийде 6 варіантів, із них 5 нових.")).toBeVisible();
  await accessible(page, "the generator of variants");
  await dialog().getByRole("button", { name: "Готово" }).click();
  const variants = page.getByRole("table", { name: "Варіанти" });
  await expect(variants.getByRole("rowheader")).toHaveText([
    "S / Білий",
    "S / Чорний",
    "M / Білий",
    "M / Чорний",
    "L / Білий",
    "L / Чорний",
  ]);
  await expect(variants.getByLabel("Ціна: L / Чорний", { exact: true })).toHaveValue("450");

  await page.getByLabel("Де", { exact: true }).selectOption({ label: "L" });
  await page.getByLabel("Значення", { exact: true }).fill("499,50");
  await page.getByRole("button", { name: "Заповнити" }).click();
  await expect(page.getByText("Заповнено 2 варіанти")).toBeVisible();
  await expect(variants.getByLabel("Ціна: L / Білий", { exact: true })).toHaveValue("499,50");
  await variants.getByLabel("Артикул: S / Білий", { exact: true }).fill("TEE-S-W");
  // The next line, as in a spreadsheet.
  await page.keyboard.press("Enter");
  await expect(variants.getByLabel("Артикул: S / Чорний", { exact: true })).toBeFocused();
  await page.keyboard.type("tee-s-w");
  await variants.getByRole("button", { name: "M / Чорний: усе про варіант" }).click();
  await dialog().getByRole("button", { name: "Фото 2" }).click();
  await dialog().getByLabel("Вага, г").fill("важка");
  await dialog().getByLabel("Приховати від покупців").check();
  await accessible(page, "one variant");
  await dialog().getByRole("button", { name: "Готово" }).click();
  await save();
  // The dialog is closed, so the mistake is shown in the line.
  await expect(variants.getByText("Вага, г: Введіть число")).toBeVisible();
  await variants.getByRole("button", { name: "M / Чорний: усе про варіант" }).click();
  await dialog().getByLabel("Вага, г").fill("180,5");
  await dialog().getByRole("button", { name: "Готово" }).click();
  await save();
  await expect(variants.getByLabel("Артикул: S / Чорний", { exact: true })).toHaveAccessibleDescription(/Такий артикул уже має/);
  await variants.getByLabel("Артикул: S / Чорний", { exact: true }).fill("TEE-S-B");
  await save();
  await expect(toast("Товар створено")).toBeVisible();

  const id = page.url().split("/").at(-1);
  type Saved = {
    media: string[];
    variants: { id: string; sku: string; status: string; weight_g: string; media: string[]; prices: object }[];
  };
  const saved = await api<Saved>(`/products/${id}`);
  expect(saved.media).toEqual([second, first]);
  expect(saved.variants[0]).toMatchObject({ sku: "TEE-S-W", prices: { UAH: { amount: "450" } } });
  expect(saved.variants[3]).toMatchObject({ status: "hidden", weight_g: "180.5", media: [first] });
  expect(saved.variants[4]).toMatchObject({ prices: { UAH: { amount: "499.5" } } });

  // One more size: variants that exist stay the same.
  await page.getByRole("button", { name: "Змінити набір" }).click();
  await choose(dialog().getByRole("combobox", { name: "Розмір: значення" }), "XL");
  await expect(dialog().getByText("Вийде 8 варіантів, із них 2 нові.")).toBeVisible();
  await dialog().getByRole("button", { name: "Прибрати: S", exact: true }).click();
  await expect(dialog().getByText("Буде прибрано 2 варіанти")).toBeVisible();
  await choose(dialog().getByRole("combobox", { name: "Розмір: значення" }), "S");
  await dialog().getByRole("button", { name: "Готово" }).click();
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  const wider = await api<Saved>(`/products/${id}`);
  expect(wider.variants).toHaveLength(8);
  expect(wider.variants.slice(0, 6).map((v) => v.id)).toEqual(saved.variants.map((v) => v.id));
});

test("the description is edited as it is going to look", async () => {
  const text = page.getByRole("textbox", { name: "Повний опис" });
  await text.click();
  await page.keyboard.type("## Про тканину\n");
  await page.keyboard.press("Control+b");
  await page.keyboard.type("Бавовна");
  await page.keyboard.press("Control+b");
  await page.keyboard.type(' 180 г/м² & "м\'яка"\n- не сідає\nне линяє\n\n');
  await page.getByRole("button", { name: "Посилання" }).click();
  await dialog().getByLabel("Адреса").fill("Догляд за тканиною");
  await page.keyboard.press("Enter");
  await expect(dialog().getByText("Це не схоже на адресу.")).toBeVisible();
  await dialog().getByLabel("Адреса").fill("example.com/care");
  await page.keyboard.press("Enter");
  await expect(text.getByRole("link")).toHaveText("https://example.com/care");
  await page.getByRole("button", { name: "Зображення", exact: true }).click();
  await dialog().getByRole("list", { name: "Усі зображення" }).getByRole("button", { name: "біла.png" }).click();
  await dialog().getByRole("button", { name: "Додати 1 фото" }).click();
  await page.getByRole("button", { name: "Таблиця" }).click();
  await page.keyboard.type("Розмір");
  await page.keyboard.press("Tab");
  await page.keyboard.type("Груди, см");
  await expect(text.getByRole("columnheader")).toHaveText(["Розмір", "Груди, см"]);
  // What is pasted from elsewhere loses everything that the shop would not show anyway.
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.setData(
      "text/html",
      `<b style="font-weight:normal" id="docs-internal"><p style="color:red" onclick="x()">Вставлено<script>x()</script>
        <span class="x">без</span> <span style="font-weight:700">зайвого</span></p></b>`,
    );
    document.activeElement?.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  });
  const [request] = await Promise.all([page.waitForRequest((r) => r.method() === "PATCH"), save()]);
  await expect(toast("Товар збережено")).toBeVisible();
  const id = page.url().split("/").at(-1);
  const { translations } = await api<{ translations: Record<string, { description_html: string }> }>(`/products/${id}`);
  // The server cleans every description. If it changes ours, the form would never be "saved".
  expect(translations.uk?.description_html).toBe(request.postDataJSON().changes.translations.uk.description_html);
  expect(translations.uk?.description_html).toContain("Вставлено без <strong>зайвого</strong>");
  await expect(page.getByText("Усе збережено")).toBeVisible();
});

test("characteristics, a brand and categories of a product", async () => {
  await open("Характеристики");
  for (const [name, kind, unit] of [
    ["Матеріал", "Вибір зі списку", ""],
    ["Щільність", "Число", "г/м²"],
    ["Можна прати в машинці", "Так або ні", ""],
  ] as const) {
    await page.getByRole("link", { name: "Додати характеристику" }).click();
    await page.getByLabel("Назва", { exact: true }).fill(name);
    await page.getByLabel("Тип").selectOption({ label: kind });
    if (unit) await page.getByLabel("Одиниця").fill(unit);
    if (name === "Матеріал") {
      await page.getByLabel("Додати значення").fill("Бавовна, Льон");
      await page.keyboard.press("Enter");
      await expect(page.getByLabel("Значення 2")).toHaveValue("Льон");
    }
    await page.getByRole("button", { name: "Додати характеристику" }).click();
    await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
    await page.getByRole("link", { name: "Характеристики", exact: true }).last().click();
  }
  await open("Товари");
  await page.getByRole("link", { name: "Футболка бавовняна" }).click();
  const add = page.getByRole("combobox", { name: "Додати характеристику" });
  await choose(add, "матер");
  await choose(page.getByRole("combobox", { name: "Матеріал" }), "бавовна");
  await choose(page.getByRole("combobox", { name: "Матеріал" }), "Еластан");
  await expect(page.getByRole("list", { name: "Матеріал" }).getByRole("listitem")).toHaveText(["Бавовна", "Еластан"]);
  await choose(add, "щільн");
  await page.getByLabel("Щільність, г/м²").fill("180,5");
  await choose(add, "прати");
  await page.getByLabel("Можна прати в машинці", { exact: true }).selectOption({ label: "Ні" });

  await choose(page.getByRole("combobox", { name: "Бренд" }), "Полотно");
  await expect(page.getByRole("combobox", { name: "Бренд" })).toHaveValue("Полотно");
  await page.getByRole("button", { name: "Вибрати категорії…" }).click();
  await dialog().getByLabel("Знайти категорію").fill("подар");
  await dialog()
    .getByRole("treeitem", { name: /Подарунки/ })
    .click();
  await dialog().getByLabel("Знайти категорію").fill("");
  await dialog().getByRole("treeitem", { name: /Одяг/ }).focus();
  await page.keyboard.press("Space");
  await accessible(page, "choosing categories");
  await dialog().getByRole("button", { name: "Готово" }).click();
  await page.getByRole("button", { name: "Зробити головною: Одяг" }).click();
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  await page.reload();
  await expect(page.getByRole("list", { name: "Категорії" }).getByRole("listitem")).toHaveText([/Одяг.*головна/, /Подарунки/]);
  await expect(page.getByLabel("Щільність, г/м²")).toHaveValue("180,5");
  await expect(page.getByLabel("Можна прати в машинці", { exact: true })).toHaveValue("false");
  await expect(page.getByRole("combobox", { name: "Бренд" })).toHaveValue("Полотно");
  await page.getByRole("button", { name: "Прибрати: Щільність" }).click();
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  await page.reload();
  await expect(page.getByRole("list", { name: "Матеріал" })).toBeVisible();
  await expect(page.getByLabel("Щільність, г/м²")).toHaveCount(0);
});

test("values of an option have an order, colours and names in other languages", async () => {
  await open("Опції");
  await page.getByRole("link", { name: "Колір" }).click();
  await page.getByLabel("Вигляд у магазині").selectOption({ label: "Кольори" });
  await page.getByLabel("Колір для «Чорний»").fill("#101010");
  await page.getByRole("button", { name: "Перемістити: Чорний" }).focus();
  await page.keyboard.press("ArrowUp");
  await expect(page.getByLabel("Значення 1")).toHaveValue("Чорний");
  await page
    .getByRole("button", { name: /Англійська/i })
    .last()
    .click();
  await page.getByLabel("Значення 1").fill("Black");
  await save();
  await expect(toast("Опцію збережено")).toBeVisible();
  await page.reload();
  await expect(page.getByLabel("Значення 1")).toHaveValue("Чорний");
  await expect(page.getByLabel("Колір для «Чорний»")).toHaveValue("#101010");
  await page.getByRole("button", { name: "Прибрати: Білий" }).click();
  await save();
  await expect(page.getByRole("alert")).toContainText("Деякі товари мають значення, яке ви прибираєте.");
  await expect(page.getByRole("alert").getByRole("listitem")).toHaveText(["Білий: 1 товар"]);
  await page.reload();

  // Two people add a colour at the same time, and both colours stay.
  const add = async (p: Page, name: string) => {
    await p.getByLabel("Додати значення").fill(name);
    await p.keyboard.press("Enter");
    await p.getByRole("button", { name: "Зберегти" }).click();
  };
  const other = await context.newPage();
  await other.goto(page.url());
  await expect(other.getByLabel("Значення 2")).toHaveValue("Білий");
  await add(page, "Синій");
  await expect(toast("Опцію збережено")).toBeVisible();
  await add(other, "Зелений");
  const notice = other.getByRole("alert").filter({ hasText: "хтось змінив" });
  await expect(notice).toContainText("Значення");
  await notice.getByRole("button", { name: "Накласти мої зміни поверх" }).click();
  await other.getByRole("button", { name: "Зберегти" }).click();
  await expect(other.locator("[aria-live=polite]").getByText("Опцію збережено")).toBeVisible();
  await other.close();
  await page.reload();
  for (const [n, name] of ["Чорний", "Білий", "Зелений", "Синій"].entries()) {
    await expect(page.getByLabel(`Значення ${n + 1}`)).toHaveValue(name);
  }
});

test("whoever does not let an option be deleted can be seen at once", async () => {
  await open("Опції");
  await expect(
    main()
      .getByRole("row", { name: /Розмір/ })
      .getByRole("link", { name: "1 товар" }),
  ).toBeVisible();
  await main().getByRole("link", { name: "Розмір" }).click();
  const remove = async () => {
    await page.getByRole("button", { name: "Видалити" }).click();
    await page.getByRole("alertdialog").getByRole("button", { name: "Видалити" }).click();
  };
  await remove();
  const problem = page.getByRole("alert").filter({ hasText: "Деякі товари мають варіанти за цією опцією." });
  await expect(problem.getByRole("listitem")).toHaveText(["Розмір: 1 товар"]);
  await accessible(page, "an option that is in use");
  await problem.getByRole("link", { name: "1 товар" }).click();
  const names = page.getByRole("table", { name: "Товари" }).getByRole("rowheader");
  await expect(names).toHaveText([/Футболка бавовняна/]);
  await expect(page.getByRole("list", { name: "Лише товари, що мають" })).toContainText("опцію Розмір");
  await page.getByRole("button", { name: "Прибрати: опцію Розмір" }).click();
  await expect(names).toHaveCount(2);
  await expect(page).toHaveURL(/\/products$/);

  // An archived product is in the way too, although the list does not show it by itself.
  const [tee] = (await api<{ items: { id: string }[] }>("/products?q=TEE-S-B")).items;
  const put = async (status: string) => {
    const headers = { origin: new URL(page.url()).origin };
    const answer = await context.request.patch(`/api/admin/v1/products/${tee?.id}`, { headers, data: { changes: { status } } });
    expect(answer.status()).toBe(204);
  };
  await put("archived");
  // Past the page, so it could not know.
  await page.reload();
  await open("Опції");
  await main()
    .getByRole("row", { name: /Розмір/ })
    .getByRole("link", { name: "1 товар" })
    .click();
  await expect(page.getByText("Ще 1 товар в архіві.")).toBeVisible();
  await page.getByRole("link", { name: "Показати", exact: true }).click();
  await expect(names).toHaveText([/Футболка бавовняна/]);
  await put("active");
});

test("a file with products: look, import, correct", async () => {
  await open("Товари");
  await page.getByRole("link", { name: "Імпорт" }).click();
  const [sample] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("button", { name: "Завантажити зразок" }).click(),
  ]);
  const good = readFileSync(await sample.path(), "utf8");
  // The sample itself must be fine; we add a line with a mistake that is seen at once, and one that is not.
  const file = `${good}3;BAD-1;Поламана ціна;дорого;;;;\r\n4;BAD-2;;12;;;;\r\n`;
  await page
    .getByLabel("Файл із товарами")
    .setInputFiles({ name: "товари.csv", mimeType: "text/csv", buffer: Buffer.from(file) });
  await expect(page.getByRole("heading", { level: 1, name: "товари.csv" })).toBeVisible();
  const fact = (name: string) =>
    main()
      .getByRole("definition")
      .and(page.locator(`dt:text-is("${name}") + dd`));
  await expect(fact("Рядків у файлі")).toHaveText("4");
  await expect(fact("Будуть пропущені через помилки")).toHaveText("1");
  await expect(page.getByRole("table", { name: "Що в стовпцях" }).getByRole("row", { name: /Стара ціна/ })).toContainText("UAH");
  const mistakes = page.getByRole("table", { name: "Помилки" });
  await expect(mistakes.getByRole("row", { name: /^4/ })).toContainText("Ціна, UAH: Введіть число");
  await accessible(page, "a checked file");
  await page.getByRole("button", { name: "Почати імпорт" }).click();
  await expect(page.getByText("Імпорт закінчено")).toBeVisible({ timeout: 30_000 });
  await expect(fact("Створено товарів")).toHaveText("2");
  await expect(mistakes.getByRole("row", { name: /^5/ })).toContainText("Назва, українська: Заповніть це поле.");
  const [broken] = await Promise.all([
    page.waitForEvent("download"),
    page.getByRole("button", { name: "Зберегти ці рядки у файл" }).click(),
  ]);
  expect(
    readFileSync(await broken.path(), "utf8")
      .trim()
      .split("\r\n"),
  ).toHaveLength(3);
  await accessible(page, "a finished import");

  await page.getByRole("link", { name: "Імпорт", exact: true }).click();
  await expect(page.getByRole("table", { name: "Попередні імпорти" }).getByRole("row", { name: /товари\.csv/ })).toContainText(
    "Готово",
  );
  const upload = (name: string, text: string) =>
    page.getByLabel("Файл із товарами").setInputFiles({ name, mimeType: "text/csv", buffer: Buffer.from(text) });
  await upload("x.csv", "a;b\n1;2");
  await expect(page.getByRole("alert")).toContainText("немає ні артикулів, ні назв");
  await upload("x.csv", 'sku,name\n1,"two\n3,four\n5,six');
  await expect(page.getByRole("alert")).toContainText("незакрита лапка");

  // The state may be called as this very app calls it.
  await upload("стани.csv", "sku,status\nMUG-1,У продажу\nTEAPOT-1,на складі\n");
  await expect(page.getByRole("heading", { level: 1, name: "стани.csv" })).toBeVisible();
  await expect(fact("Будуть пропущені через помилки")).toHaveText("1");
  await expect(mistakes.getByRole("row", { name: /^3/ })).toContainText("Стан: Таке значення не підходить.");
  await page.getByRole("link", { name: "Імпорт", exact: true }).click();

  // What spreadsheets do to prices and barcodes is explained in words.
  await upload("ціни.csv", "sku,price,ean\nMUG-1,1299,90,\nTEAPOT-1,1.234,\nTEE-S-W,450,4.82012E+12\n");
  await expect(page.getByRole("heading", { level: 1, name: "ціни.csv" })).toBeVisible();
  await expect(mistakes.getByRole("row", { name: /^2/ })).toContainText("Комірок більше, ніж стовпців");
  await expect(mistakes.getByRole("row", { name: /^3/ })).toContainText("Ціна, UAH: Введіть число");
  await expect(mistakes.getByRole("row", { name: /^4/ })).toContainText("цифри втрачено");
  await expect(page.getByText("Помилки є в кожному рядку")).toBeVisible();

  // The shop itself breaks in the middle: this is not the end. The state is made up, the buttons are real.
  const started: string[] = [];
  await page.route(/\/imports\/[\w-]+$/, async (route) => {
    const response = await route.fetch();
    await route.fulfill({
      response,
      json: { ...(await response.json()), state: started.length ? "running" : "stuck", processed: 2 },
    });
  });
  await page.route(/\/imports\/[\w-]+\/start$/, (route) => {
    started.push(route.request().url());
    return route.fulfill({ status: 204 });
  });
  await page.reload();
  await expect(page.getByRole("alert")).toContainText("Імпорт обірвався");
  await expect(page.getByText("Імпорт закінчено")).toHaveCount(0);
  await expect(page.getByRole("progressbar")).toHaveAttribute("value", "2");
  await expect(page.getByRole("button", { name: "Зупинити" })).toBeVisible();
  await accessible(page, "an import that has broken off");
  await page.getByRole("button", { name: "Продовжити" }).click();
  await expect(page.getByRole("heading", { name: "Імпортуємо" })).toBeVisible();
  expect(started).toHaveLength(1);
  await page.unrouteAll({ behavior: "wait" });
  await page.reload();
  await page.getByRole("button", { name: "Не імпортувати" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Імпорт товарів" })).toBeVisible();
});

test("the list: search, filters, and Back leads to the same place", async () => {
  await open("Товари");
  const table = page.getByRole("table", { name: "Товари" });
  await expect(table.getByRole("rowheader")).toHaveCount(4);
  await page.getByRole("searchbox").fill("чай");
  await expect(table.getByRole("rowheader")).toHaveCount(2);
  await page.getByRole("button", { name: /^Категорія/ }).click();
  await dialog().getByRole("button", { name: "Без категорії" }).click();
  await expect(table.getByRole("rowheader")).toHaveText([/Чай чорний цейлонський/]);
  await expect(page).toHaveURL(/q=.*category=none/);
  await table.getByRole("link").click();
  await expect(page.getByRole("heading", { level: 1, name: "Чай чорний цейлонський" })).toBeVisible();
  await page.goBack();
  await expect(page.getByRole("searchbox")).toHaveValue("чай");
  await expect(table.getByRole("rowheader")).toHaveCount(1);
  await page.getByRole("searchbox").fill("нічого такого");
  await expect(page.getByRole("heading", { name: "Нічого не знайдено" })).toBeVisible();
  await page.getByRole("button", { name: "Скинути фільтри" }).last().click();
  await expect(table.getByRole("rowheader")).toHaveCount(4);
  await choose(page.getByRole("combobox", { name: "Бренд" }), "Полотно");
  await expect(table.getByRole("rowheader")).toHaveText([/Футболка/]);
  await expect(table.getByRole("row", { name: /Футболка/ })).toContainText(/450–499,50\sгрн/);

  await page.getByRole("button", { name: "Експорт" }).click();
  await expect(dialog().getByText("У файлі буде 1 товар")).toBeVisible();
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    dialog()
      .getByRole("link", { name: /Для Excel/ })
      .click(),
  ]);
  const csv = readFileSync(await file.path(), "utf8");
  expect(csv.split("\n")[0]).toContain(";sku;");
  expect(csv.match(/TEE-S-/g)).toHaveLength(2);
  // Descriptions are most of the file, and seldom needed.
  expect(csv).not.toContain("Про тканину");
  await page.getByRole("button", { name: "Експорт" }).click();
  await dialog().getByLabel("Разом із повними описами").check();
  const [full] = await Promise.all([
    page.waitForEvent("download"),
    dialog()
      .getByRole("link", { name: /Звичайний CSV/ })
      .click(),
  ]);
  expect(readFileSync(await full.path(), "utf8")).toContain("Про тканину");
  await page.getByRole("button", { name: "Скинути фільтри" }).click();
});

test("prices of many products at once", async () => {
  const table = page.getByRole("table", { name: "Товари" });
  await page.getByLabel("Вибрати все на цій сторінці").check();
  const bar = page.getByRole("region", { name: "Вибрано 4 товари" });
  await bar.getByRole("button", { name: "Змінити…" }).click();
  await dialog().getByLabel("Що зробити").selectOption({ label: "Змінити ціни" });
  await dialog().getByRole("button", { name: "Застосувати" }).click();
  await expect(dialog().getByLabel("На скільки відсотків")).toHaveAccessibleDescription(/Число від/);
  // Ninety-five per cent off and rounded to hundreds is nothing: the shop does not give things away by mistake.
  await dialog().getByLabel("На скільки відсотків").fill("95");
  await dialog().getByLabel("Округлити").selectOption("100");
  await expect(dialog().getByText(/Футболка бавовняна: 450–499,50\sгрн не зміниться/)).toBeVisible();
  await dialog().getByRole("button", { name: "Застосувати" }).click();
  await expect(dialog().getByText("Не вдалося змінити 4 товари")).toBeVisible();
  await expect(
    dialog()
      .getByText(/Ціна замала для такого округлення/)
      .first(),
  ).toBeVisible();
  await dialog().getByRole("button", { name: "Готово" }).click();
  await bar.getByRole("button", { name: "Змінити…" }).click();
  await dialog().getByLabel("Що зробити").selectOption({ label: "Змінити ціни" });
  await dialog().getByLabel("На скільки відсотків").fill("10");
  await dialog().getByLabel("Округлити").selectOption("1");
  await expect(dialog().getByText(/450–499,50\sгрн → 405–450\sгрн/)).toBeVisible();
  await accessible(page, "changing prices");
  await dialog().getByRole("button", { name: "Застосувати" }).click();
  await expect(dialog().getByText("Змінено 4 товари")).toBeVisible();
  await dialog().getByRole("button", { name: "Готово" }).click();
  // The example was true.
  await expect(table.getByRole("row", { name: /Футболка/ })).toContainText(/405–450\sгрн/);
  await expect(table.getByRole("row", { name: /цейлонський/ })).toContainText(/135\sгрн/);

  await bar.getByRole("button", { name: "Змінити…" }).click();
  await dialog().getByLabel("Що зробити").selectOption({ label: "Додати в категорії" });
  await dialog().getByRole("treeitem", { name: /Напої/ }).click();
  await dialog().getByRole("button", { name: "Застосувати" }).click();
  await expect(dialog().getByText("Змінено 4 товари")).toBeVisible();
  await dialog().getByRole("button", { name: "Готово" }).click();
  await page.getByRole("button", { name: "Скасувати вибір" }).click();
  await expect(bar).toHaveCount(0);

  // Something is deleted by another person while it is selected here.
  await table.getByRole("checkbox", { name: "Вибрати Чашка «Ранок»" }).check();
  await table.getByRole("checkbox", { name: /Вибрати Чайник/ }).check();
  const teapot = (await api<{ items: { id: string }[] }>("/products?q=TEAPOT-1")).items[0];
  await context.request.delete(`/api/admin/v1/products/${teapot?.id}`, { headers: { origin: new URL(page.url()).origin } });
  await page.getByRole("button", { name: "Видалити" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Видалити назавжди" }).click();
  await expect(dialog().getByText("Видалено 1 товар")).toBeVisible();
  await expect(dialog().getByText(/Чайник скляний.*Не знайдено/)).toBeVisible();
  await dialog().getByRole("button", { name: "Готово" }).click();
  await expect(table.getByRole("rowheader")).toHaveCount(2);
});

test("the number in the tree leads to exactly as many products", async () => {
  const gifts = (await api<{ id: string; names: { uk: string }; parent_id: string | null }[]>("/categories")).find(
    (c) => c.names.uk === "Подарунки" && c.parent_id,
  );
  const headers = { origin: new URL(page.url()).origin };
  const card = await context.request.post("/api/admin/v1/products", {
    headers,
    data: { translations: { uk: { name: "Листівка" } }, categories: [gifts?.id] },
  });
  await open("Категорії");
  // Two lie right here, and the card is one level deeper.
  await page.getByRole("treeitem", { name: /Напої/ }).getByRole("link", { name: "2 товари" }).click();
  await expect(page).toHaveURL(/category=[\w-]+&direct=true$/);
  const names = page.getByRole("table", { name: "Товари" }).getByRole("rowheader");
  await expect(names).toHaveCount(2);
  const inside = page.getByRole("checkbox", { name: "Напої: разом із підкатегоріями" });
  await expect(inside).not.toBeChecked();
  await accessible(page, "one category without subcategories");
  await inside.check();
  await expect(names).toHaveCount(3);
  await expect(page).not.toHaveURL(/direct/);
  await page.reload();
  await expect(inside).toBeChecked();
  await inside.uncheck();
  await expect(names).toHaveCount(2);
  await context.request.delete(`/api/admin/v1/products/${(await card.json()).id}`, { headers });
  await open("Товари");
});

test("what is seldom needed is folded, and a mistake unfolds it", async () => {
  await page.getByRole("link", { name: "Чай чорний цейлонський" }).click();
  const quantity = page.getByRole("button", { name: "Вид і кількість" });
  const most = page.getByLabel("Найбільша кількість");
  await expect(quantity).toHaveAttribute("aria-expanded", "false");
  await expect(quantity).toHaveAccessibleDescription("Річ, яку доставляють · від 1 шт.");
  await expect(most).toBeHidden();
  await quantity.focus();
  await page.keyboard.press("Enter");
  await most.fill("0,5");
  await quantity.click();
  await expect(most).toBeHidden();
  await expect(quantity).toHaveAccessibleDescription("Річ, яку доставляють · від 1 шт. · до 0,5 шт.");
  await save();
  await expect(quantity).toHaveAttribute("aria-expanded", "true");
  await expect(most).toBeFocused();
  await expect(most).toHaveAccessibleDescription(/Не менше за найменшу кількість/);
  await most.fill("5");
  await expect(most).toBeVisible();

  // The same with a mistake that only the server knows about, in a language that is not shown.
  const seo = page.getByRole("button", { name: "Для пошукових систем" });
  const title = page.getByLabel("Заголовок", { exact: true });
  await expect(seo).toHaveAccessibleDescription("Візьмемо назву й опис");
  await seo.click();
  await page
    .getByRole("button", { name: /Англійська/i })
    .last()
    .click();
  await title.fill("x".repeat(301));
  await page
    .getByRole("button", { name: /Українська/i })
    .last()
    .click();
  await seo.click();
  await expect(seo).toHaveAccessibleDescription("Заповнено: англійська");
  await save();
  await expect(title).toBeFocused();
  await expect(title).toHaveAccessibleDescription(/Цей текст задовгий/);
  await accessible(page, "an unfolded mistake");
  await title.fill("Ceylon tea");
  await save();
  await expect(toast("Товар збережено")).toBeVisible();

  // What is filled in is seen at once.
  await page.reload();
  await expect(most).toHaveValue("5");
  await expect(seo).toHaveAttribute("aria-expanded", "true");
  await most.fill("");
  await page
    .getByRole("button", { name: /Англійська/i })
    .last()
    .click();
  await title.fill("");
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  await page.reload();
  await expect(seo).toHaveAttribute("aria-expanded", "false");
});

test("a video in the gallery is only marked", async () => {
  const asked: string[] = [];
  const listen = (r: { url: () => string }) => r.url().includes("?w=") && asked.push(r.url());
  page.on("request", listen);
  // Enough of a file for the server to see what it is.
  const buffer = Buffer.from("\0\0\0\x18ftypmp42\0\0\0\0mp42isom", "latin1");
  await page.getByLabel("виберіть файли").setInputFiles({ name: "чай.mp4", mimeType: "video/mp4", buffer });
  const gallery = page.getByRole("list", { name: "Фото" }).getByRole("listitem");
  await expect(gallery).toHaveCount(1);
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  await page.reload();
  await expect(gallery.locator("svg").first()).toBeVisible();
  await expect(gallery.locator("img")).toHaveCount(0);
  expect(asked).toEqual([]);
  page.off("request", listen);
  await page.getByRole("button", { name: "Прибрати фото 1" }).click();
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  await open("Товари");
});

test("two people edit the same product", async () => {
  await page.getByRole("link", { name: "Чай чорний цейлонський" }).click();
  await page.getByLabel("Короткий опис").fill("Міцний і духмяний");
  const other = await context.newPage();
  await other.goto(page.url());
  await other.getByLabel("Ціна, UAH", { exact: true }).fill("139");
  await other.getByLabel("Стан").selectOption({ label: "Чернетка" });
  await other.getByRole("button", { name: "Зберегти" }).click();
  await expect(other.locator("[aria-live=polite]").getByText("Товар збережено")).toBeVisible();
  await other.close();

  await save();
  const notice = page.getByRole("alert").filter({ hasText: "хтось змінив цей товар" });
  await expect(notice).toBeFocused();
  await expect(notice).toContainText("У продажу → Чернетка");
  await expect(notice).toContainText("Варіанти");
  await expect(page.getByLabel("Короткий опис")).toHaveValue("Міцний і духмяний");
  await accessible(page, "a conflict");
  await notice.getByRole("button", { name: "Накласти мої зміни поверх" }).click();
  // Both edits are there.
  await expect(page.getByLabel("Короткий опис")).toHaveValue("Міцний і духмяний");
  await expect(page.getByLabel("Ціна, UAH", { exact: true })).toHaveValue("139");
  await save();
  await expect(toast("Товар збережено")).toBeVisible();
  await page.reload();
  await expect(page.getByLabel("Короткий опис")).toHaveValue("Міцний і духмяний");
  await expect(page.getByLabel("Стан")).toHaveValue("draft");
});

test("a copy, the history and deleting", async () => {
  await page.getByRole("button", { name: "Зробити копію" }).click();
  await expect(toast("Це копія. Вона поки що чернетка.")).toBeVisible();
  await page.getByRole("link", { name: "Історія" }).click();
  await expect(page.getByText("Створено товар")).toBeVisible();
  await accessible(page, "the history of a product");
  await page.goBack();
  await page.getByRole("button", { name: "Видалити" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Видалити" }).click();
  await expect(toast("Товар видалено")).toBeVisible();
  await expect(page.getByRole("heading", { level: 1, name: "Товари" })).toBeVisible();
  await expect(page.getByRole("table", { name: "Товари" }).getByRole("rowheader")).toHaveCount(2);
});

test("a person without the right to prices changes everything else", async ({ browser }) => {
  await open("Ролі");
  await page.getByRole("link", { name: "Контент-менеджер" }).click();
  await page.getByLabel("Створювати, змінювати й видаляти товари").check();
  await expect(page.getByLabel("Бачити товари")).toBeChecked();
  await expect(page.getByLabel("Змінювати ціни")).not.toBeChecked();
  await save();
  await expect(toast("Роль збережено")).toBeVisible();

  const theirs = await browser.newContext();
  const problems = watch(theirs);
  const guest = await theirs.newPage();
  await guest.goto("/admin/products");
  await signIn(guest, MANAGER);
  await guest.getByRole("link", { name: "Футболка бавовняна" }).click();
  await expect(guest.getByLabel("Ціна: S / Білий", { exact: true })).toBeDisabled();
  await expect(guest.getByLabel("Що", { exact: true })).not.toContainText("Ціна");
  await guest.getByLabel("Артикул: S / Білий", { exact: true }).fill("TEE-S-WHITE");
  // A variant with a price can be neither removed nor split: that would change prices too.
  await guest.getByRole("button", { name: "S / Білий: усе про варіант" }).click();
  await expect(guest.getByRole("button", { name: "Прибрати варіант" })).toHaveAttribute("aria-disabled", "true");
  await guest.getByRole("dialog").getByRole("button", { name: "Готово" }).click();
  await guest.getByRole("button", { name: "Змінити набір" }).click();
  const generator = guest.getByRole("dialog");
  await expect(generator.getByText("ваша роль не дозволяє змінювати ціни")).toBeVisible();
  await expect(generator.getByRole("button", { name: /^Прибрати|Не різняться|Без варіантів/ })).toHaveCount(0);
  await expect(generator.getByRole("combobox")).toHaveCount(2);
  await generator.getByRole("combobox", { name: "Розмір: значення" }).fill("XXL");
  await guest.keyboard.press("Enter");
  await expect(generator.getByText("Вийде 10 варіантів, із них 2 нові.")).toBeVisible();
  await generator.getByRole("button", { name: "Готово" }).click();
  await expect(guest.getByLabel("Ціна: XXL / Білий", { exact: true })).toHaveValue("");
  await guest.getByLabel("Короткий опис").fill("На кожен день");
  await guest.getByRole("button", { name: "Зберегти" }).click();
  await expect(guest.locator("[aria-live=polite]").getByText("Товар збережено")).toBeVisible();
  await guest.goto("/admin/products/new");
  await expect(guest.getByText("Ваша роль не дозволяє змінювати ціни.")).toBeVisible();
  await guest.getByLabel("Назва", { exact: true }).fill("Товар без ціни");
  await guest.getByRole("button", { name: "Зберегти" }).click();
  await expect(guest.locator("[aria-live=polite]").getByText("Товар створено")).toBeVisible();
  await guest.goto("/admin/products");
  await guest.getByRole("checkbox", { name: "Вибрати Товар без ціни" }).check();
  await guest.getByRole("button", { name: "Змінити…" }).click();
  await expect(guest.getByLabel("Що зробити")).not.toContainText("Змінити ціни");

  // And one who may only look: nothing can be changed, but everything can be seen.
  await page.getByLabel("Створювати, змінювати й видаляти товари").uncheck();
  await save();
  await expect(toast("Роль збережено")).toBeVisible();
  await guest.goto("/admin/products");
  await expect(guest.getByRole("link", { name: "Додати товар" })).toHaveCount(0);
  await expect(guest.getByRole("checkbox")).toHaveCount(0);
  await guest.getByRole("link", { name: "Футболка бавовняна" }).click();
  await expect(guest.getByLabel("Назва", { exact: true })).toBeDisabled();
  await expect(guest.getByRole("button", { name: "Зберегти" })).toHaveCount(0);
  await guest
    .getByRole("button", { name: /Англійська/i })
    .first()
    .click();
  await expect(guest.getByLabel("Назва", { exact: true })).toHaveValue("");
  await guest.getByRole("button", { name: "S / Білий: усе про варіант" }).click();
  await expect(guest.getByRole("dialog").getByLabel("Ціна, UAH", { exact: true })).toBeDisabled();
  expect(problems).toEqual([]);
  await theirs.close();
});

/** Where the storefront of the store with a domain is: the scheme and the port of the admin panel. */
const storefront = (domain: string) => {
  const { protocol, port } = new URL(page.url());
  return `${protocol}//${domain}${port && `:${port}`}`;
};
const openInStore = () => page.getByRole("link", { name: "Відкрити в магазині" });
/** The screen that is open now, also as a phone shows it. */
const checkScreen = async (what: string) => {
  await accessible(page, what);
  await page.setViewportSize({ width: 360, height: 740 });
  await fits(page, what);
  await page.setViewportSize({ width: 1280, height: 720 });
};

test("the address of a page: a taken one is refused, a new one leads to the storefront", async () => {
  const [tea] = (await api<{ items: { id: string }[] }>("/products?q=цейлонський")).items;
  const taken = (await api<{ addresses: { uk: string } }>(`/products/${tea?.id}`)).addresses.uk;
  await open("Товари");
  await page.getByRole("link", { name: "Футболка бавовняна" }).click();
  const seo = page.getByRole("button", { name: "Для пошукових систем" });
  const address = page.getByLabel("Адреса сторінки");
  await seo.click();
  const made = await address.inputValue();
  await address.fill(taken);
  // Folded again: a mistake that only the server can see has to unfold it.
  await seo.click();
  await save();
  await expect(address).toBeFocused();
  await expect(address).toHaveAccessibleDescription(/вже веде на іншу сторінку/);
  await checkScreen("an address that is taken");
  await address.fill("/Futbolka/");
  await save();
  await expect(address).toHaveValue("futbolka");
  await page.reload();
  await seo.click();
  await expect(address).toHaveValue("futbolka");
  await expect(openInStore()).toHaveAttribute("href", `${storefront("kava.example.com")}/futbolka`);
  await expect(openInStore()).toHaveAttribute("target", "_blank");
  await expect(openInStore()).toHaveAttribute("rel", "noreferrer");
  // Emptied, it is made from the name again, although the product has had this address before.
  await address.fill("");
  await save();
  await expect(address).toHaveValue(made);

  await open("Категорії");
  await page.getByRole("tree").getByRole("link", { name: "Напої" }).click();
  await expect(openInStore()).toHaveAttribute("href", `${storefront("kava.example.com")}/${await address.inputValue()}`);
  await checkScreen("the address of a category");
});

test("tax rates, classes and prices without the tax", async () => {
  await open("Податки");
  await expect(page.getByRole("heading", { name: "Ставок ще немає" })).toBeVisible();
  await page.getByRole("button", { name: "Додати клас" }).click();
  await dialog().getByLabel("Назва", { exact: true }).fill("Книги");
  await dialog().getByRole("button", { name: "Додати клас" }).click();
  await expect(toast("Клас додано")).toBeVisible();
  await page.getByRole("button", { name: "Додати ставку" }).click();
  await dialog().getByLabel("Назва", { exact: true }).fill("ПДВ 20%");
  await choose(dialog().getByRole("combobox", { name: "Країна" }), "Україна");
  await dialog().getByLabel("Ставка, %").fill("багато");
  await dialog().getByRole("button", { name: "Додати ставку" }).click();
  await expect(dialog().getByLabel("Ставка, %")).toHaveAccessibleDescription(/Число від 0 до 999/);
  await dialog().getByLabel("Ставка, %").fill("19,5");
  await checkScreen("a new rate");
  await dialog().getByRole("button", { name: "Додати ставку" }).click();
  const rate = page.getByRole("table", { name: "Ставки" }).getByRole("row", { name: /ПДВ 20%/ });
  await expect(rate).toContainText("Україна");
  await expect(rate).toContainText("19,5");

  const prices = async () => (await api<{ prices: { code: string; prices_include_tax: boolean }[] }>("/taxes")).prices;
  const uah = page.getByLabel("Ціни в UAH уже з податком");
  await uah.uncheck();
  await save();
  await expect.poll(async () => (await prices()).find((p) => p.code === "UAH")?.prices_include_tax).toBe(false);
  await page.reload();
  await expect(uah).not.toBeChecked();
  await checkScreen("taxes");

  // Nothing is left behind: the tests of the storefront count on prices as they are written.
  await uah.check();
  await save();
  await expect.poll(async () => (await prices()).every((p) => p.prices_include_tax)).toBe(true);
  const remove = async () => {
    await dialog().getByRole("button", { name: "Видалити" }).click();
    await page.getByRole("alertdialog").getByRole("button", { name: "Видалити" }).click();
  };
  await rate.getByRole("button", { name: "ПДВ 20%" }).click();
  await remove();
  await expect(page.getByRole("heading", { name: "Ставок ще немає" })).toBeVisible();
  const classes = page.getByRole("table", { name: "Класи товарів" });
  await classes.getByRole("button", { name: "Книги" }).click();
  await remove();
  await expect(classes.getByRole("row", { name: /Книги/ })).toHaveCount(0);
});

test("the country of a store and prices with the tax", async () => {
  await open("Магазини");
  await main().getByRole("link", { name: "Посуд" }).click();
  // It has no domain of its own, so it is served at the address of the admin panel.
  await expect(openInStore()).toHaveAttribute("href", `${new URL(page.url()).origin}/`);
  const country = page.getByRole("combobox", { name: "Країна" });
  const withTax = page.getByLabel("Показувати ціни з податком");
  await expect(country).toHaveAccessibleDescription(/податки в цінах не враховуються/);
  await choose(country, "Україна");
  await withTax.uncheck();
  await save();
  await expect(toast("Магазин збережено")).toBeVisible();
  await page.reload();
  await expect(country).toHaveValue("Україна");
  await expect(withTax).not.toBeChecked();
  await checkScreen("a store with a country");
  await withTax.check();
  await save();
  const stores = () => api<{ name: string; show_prices_with_tax: boolean }[]>("/stores");
  await expect.poll(async () => (await stores()).find((s) => s.name === "Посуд")?.show_prices_with_tax).toBe(true);
});

const SCREENS = [
  "/products",
  "/products?q=nothing",
  "/products/new",
  "/products/import",
  "/categories",
  "/categories/new",
  "/brands",
  "/options",
  "/options/new",
  "/attributes",
  "/attributes/new",
  "/taxes",
];
for (const colorScheme of ["light", "dark"] as const) {
  test(`every screen of the catalogue is accessible and fits a phone, ${colorScheme} theme`, async () => {
    test.setTimeout(180_000);
    await page.emulateMedia({ colorScheme });
    const [products, categories, options, attributes] = await Promise.all([
      api<{ items: { id: string }[] }>("/products?q=футболка").then((p) => p.items),
      ...["categories", "options", "attributes"].map((x) => api<{ id: string }[]>(`/${x}`)),
    ]);
    const one = [
      `/products/${products[0]?.id}`,
      `/products?category=${categories?.[0]?.id}&direct=true&uses=${options?.[0]?.id}`,
      `/categories/${categories?.[0]?.id}`,
      `/options/${options?.[0]?.id}`,
      `/attributes/${attributes?.[0]?.id}`,
    ];
    for (const path of [...SCREENS, ...one]) {
      await page.goto(`/admin${path}`);
      await settled(page);
      await accessible(page, `${path}, ${colorScheme}`);
      await page.setViewportSize({ width: 360, height: 740 });
      await fits(page, path);
      if (colorScheme === "light") await accessible(page, `${path} on a phone`);
      await page.setViewportSize({ width: 1280, height: 720 });
    }
  });
}

test("without a store the catalogue asks to create one", async () => {
  await page.emulateMedia({ colorScheme: "light" });
  // The stores cannot be deleted, so the refusal is made up.
  await page.route("**/api/admin/v1/catalog", (r) =>
    r.fulfill({ status: 409, json: { status: 409, code: "no_store", detail: "create a store first" } }),
  );
  await page.goto("/admin/products");
  await expect(page.getByRole("heading", { name: "Спершу створіть магазин" })).toBeVisible();
  await expect(main().getByRole("link", { name: "Створити магазин" })).toBeVisible();
  await page.unroute("**/api/admin/v1/catalog");
  await page.goto("/admin/");
  await expect(page.getByRole("heading", { name: `Вітаємо, ${OWNER.name}` })).toBeVisible();
});
