import { type BrowserContext, expect, type Page, test } from "@playwright/test";
import { accessible, fits, MANAGER, module, OWNER, ownerLink, repack, SESSION, settled, signIn, totp, watch } from "./helpers";

test.describe.configure({ mode: "serial" });

let context: BrowserContext;
let page: Page;
let errors: string[];
let secret = "";
/** The same note may still be there from the previous test. */
const toast = (text: string) => page.locator("[aria-live=polite]").getByText(text).last();

test.beforeAll(async ({ browser }) => {
  context = await browser.newContext();
  errors = watch(context);
  page = await context.newPage();
});
test.afterEach(() => {
  expect(errors.splice(0), "errors in the console").toEqual([]);
});
test.afterAll(async () => {
  await context.storageState({ path: SESSION });
  await context.close();
});

test("the owner is created by the link, and the secret leaves the address at once", async () => {
  await page.goto(ownerLink());
  await expect(page.getByRole("heading", { name: "Створіть власника" })).toBeVisible();
  expect(page.url()).toMatch(/\/admin\/link$/);
  await accessible(page, "creating the owner");

  await page.getByRole("button", { name: "Створити й увійти" }).click();
  await expect(page.getByLabel("Ваше ім'я")).toBeFocused();
  await expect(page.getByText("Заповніть це поле.")).toHaveCount(3);

  await page.getByLabel("Ваше ім'я").fill(OWNER.name);
  await page.getByLabel("Електронна пошта").fill("olena@");
  await page.getByLabel("Новий пароль").fill("short");
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Новий пароль")).toHaveAccessibleDescription(/Щонайменше 10 символів\./);
  await page.getByLabel("Новий пароль").fill(OWNER.password);
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Електронна пошта")).toHaveAccessibleDescription(/не схоже на адресу/);
  await page.getByLabel("Електронна пошта").fill(OWNER.email);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: `Вітаємо, ${OWNER.name}` })).toBeVisible();

  // The link works once.
  const other = await context.newPage();
  await other.goto(ownerLink());
  await expect(other.getByRole("heading", { name: "Це посилання вже не діє" })).toBeVisible();
  await other.close();
});

test("a strong action leads to two-factor sign-in and then finishes by itself", async () => {
  await page.getByRole("link", { name: "Ролі", exact: false }).first().click();
  await page.getByRole("link", { name: "Створити роль" }).click();
  await page.getByLabel("Назва").fill("Контент-менеджер");
  await page.getByLabel("Завантажувати й видаляти файли").check();
  await expect(page.getByLabel("Бачити файли")).toBeChecked();
  await page.getByLabel("Бачити магазини").check();
  await page.getByRole("button", { name: "Створити роль" }).click();

  const dialog = page.getByRole("dialog", { name: "Спершу потрібен двофакторний вхід" });
  await expect(dialog).toBeVisible();
  await accessible(page, "the dialog about two-factor sign-in");
  await dialog.getByRole("button", { name: "Налаштувати" }).click();
  await expect(dialog.getByRole("img", { name: /QR-код/ })).toBeVisible();
  secret = await dialog.getByLabel(/Не вдається відсканувати/).inputValue();
  await dialog.getByLabel("Код", { exact: true }).fill("000000");
  await dialog.getByRole("button", { name: "Увімкнути" }).click();
  await expect(dialog.getByText("Неправильний код.")).toBeVisible();
  const code = totp(secret);
  await dialog.getByLabel("Код", { exact: true }).fill(`${code.slice(0, 3)} ${code.slice(3)}`);
  await dialog.getByRole("button", { name: "Увімкнути" }).click();

  // The recovery codes are shown once, so Escape must not hide them.
  await expect(dialog.getByRole("listitem")).toHaveCount(10);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(dialog.getByRole("listitem")).toHaveCount(10);
  await dialog.getByRole("button", { name: "Коди збережено" }).click();

  await expect(toast("Роль створено")).toBeVisible();
  await expect(page.getByRole("link", { name: "Контент-менеджер" })).toBeVisible();
});

test("signing out and in with a code", async () => {
  await page.getByRole("button", { name: "Вийти" }).click();
  await expect(page.getByRole("heading", { name: "Вхід до магазину" })).toBeVisible();
  await signIn(page, { ...OWNER, password: "wrong-password" });
  await expect(page.getByRole("alert")).toContainText("Неправильна пошта або пароль.");
  await signIn(page, OWNER);
  await expect(page.getByRole("heading", { name: "Двофакторний вхід" })).toBeVisible();
  await accessible(page, "entering the code");
  await page.getByLabel("Код", { exact: true }).fill(totp(secret, 1));
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: `Вітаємо, ${OWNER.name}` })).toBeVisible();
});

test("two stores", async () => {
  await page
    .getByRole("link", { name: /^Магазини/ })
    .first()
    .click();
  for (const [name, code] of [
    ["Кава й чай", "kava"],
    ["Посуд", "posud"],
  ] as const) {
    await page.getByRole("link", { name: "Створити магазин" }).click();
    await page.getByLabel("Назва").fill(name);
    if (code === "kava") {
      await page.getByLabel("Код", { exact: true }).fill("Кава");
      await page.getByLabel("Основна валюта").selectOption("UAH");
      await page.getByRole("button", { name: "Створити магазин" }).click();
      await expect(page.getByLabel("Код", { exact: true })).toBeFocused();
      await expect(page.getByLabel("Код", { exact: true })).toHaveAccessibleDescription(/Лише малі латинські літери/);
    }
    await page.getByLabel("Код", { exact: true }).fill(code);
    await page.getByLabel("Основна валюта").selectOption("UAH");
    await expect(page.getByLabel("Часовий пояс")).toHaveValue("Europe/Kyiv");
    await page.getByRole("button", { name: "Створити магазин" }).click();
    await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
    await page.getByRole("link", { name: "Магазини", exact: true }).first().click();
  }
  await page.getByRole("link", { name: "Кава й чай" }).click();
  await page.getByRole("button", { name: "Додати домен" }).click();
  await page.getByLabel("Основний домен").fill("https://kava.example.com/");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(page.getByText("Один із рядків — не домен.")).toBeVisible();
  await page.getByLabel("Основний домен").fill("kava.example.com");
  await page.getByLabel("Стан").selectOption("live");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(toast("Магазин збережено")).toBeVisible();
  await expect(page.getByRole("main").getByText("Відкрито").first()).toBeVisible();
});

test("unsaved changes are not lost silently", async () => {
  await page.getByLabel("Назва").fill("Кава, чай і какао");
  await page.goBack();
  const question = page.getByRole("alertdialog", { name: "Вийти без збереження?" });
  await question.getByRole("button", { name: "Залишитися" }).click();
  await expect(page.getByLabel("Назва")).toHaveValue("Кава, чай і какао");
  await page.getByRole("link", { name: "Файли", exact: true }).click();
  await question.getByRole("button", { name: "Вийти без збереження" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Файли" })).toBeVisible();
  await page.goBack();
  await expect(page.getByLabel("Назва")).toHaveValue("Кава й чай");
});

test("an invited person sees only what the role allows", async ({ browser }) => {
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Перейти до…" }).fill("запросити");
  await page.keyboard.press("Enter");
  await page.getByLabel("Ім'я").fill(MANAGER.name);
  await page.getByLabel("Електронна пошта").fill(MANAGER.email);
  await page.getByLabel("Роль", { exact: true }).selectOption({ label: "Контент-менеджер" });
  await page.getByRole("button", { name: "Створити запрошення" }).click();
  const link = await page.getByLabel("Одноразове посилання").inputValue();
  expect(link).toContain("/admin/link#");
  await accessible(page, "the invitation");

  const theirs = await browser.newContext();
  const problems = watch(theirs);
  const guest = await theirs.newPage();
  await guest.goto(link);
  await expect(guest.getByText(`${MANAGER.name}, задайте пароль`)).toBeVisible();
  await guest.getByLabel("Новий пароль").fill(MANAGER.password);
  await guest.keyboard.press("Enter");
  await expect(guest.getByRole("heading", { name: `Вітаємо, ${MANAGER.name}` })).toBeVisible();
  const menu = guest.getByRole("navigation", { name: "Головне меню" }).getByRole("link");
  await expect(menu).toHaveText(["Магазини", "Файли"]);
  // Not even by typing the address.
  await guest.goto("/admin/staff");
  await expect(guest.getByRole("heading", { name: "Немає доступу" })).toBeVisible();
  await guest.goto("/admin/stores/new");
  await expect(guest.getByRole("heading", { name: "Створити магазин" })).toBeVisible();
  expect(problems).toEqual([]);
  await theirs.close();
});

test("the password is asked again, and the same action finishes by itself", async () => {
  await page.getByRole("link", { name: "До списку" }).click();
  await page.getByRole("link", { name: MANAGER.name }).click();
  await page.getByLabel("Ім'я").fill("Тарас Григорович Бондар");
  // The server asks only when 15 minutes have passed since the last time, so the first refusal is made up here.
  // Everything after it is real: the check of the password and the repeated request.
  let sent = 0;
  await page.route("**/api/admin/v1/staff/*", async (route) => {
    sent += 1;
    if (sent > 1) return route.continue();
    await route.fulfill({
      status: 403,
      contentType: "application/problem+json",
      body: JSON.stringify({ status: 403, code: "confirm_required", detail: "enter the password again to do this" }),
    });
  });
  await page.getByRole("button", { name: "Зберегти" }).click();
  const dialog = page.getByRole("dialog", { name: "Це досі ви?" });
  await expect(dialog.getByLabel("Пароль", { exact: true })).toBeFocused();
  await accessible(page, "the question about the password");
  await dialog.getByLabel("Пароль", { exact: true }).fill("not-my-password");
  await page.keyboard.press("Enter");
  await expect(dialog.getByText("Неправильний пароль.")).toBeVisible();
  expect(sent).toBe(1);
  await dialog.getByLabel("Пароль", { exact: true }).fill(OWNER.password);
  await page.keyboard.press("Enter");
  await expect(toast("Дані співробітника оновлено")).toBeVisible();
  await expect(page.getByRole("heading", { level: 1, name: "Тарас Григорович Бондар" })).toBeVisible();
  expect(sent).toBe(2);
  await page.unroute("**/api/admin/v1/staff/*");
});

test("when the session ends, the work continues from the same place", async () => {
  await page.getByLabel("Ім'я").fill(MANAGER.name);
  await context.clearCookies();
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(page.getByText("Сеанс завершився.")).toBeVisible();
  await signIn(page, OWNER);
  // Two steps ahead would be too far for the server, so wait for a code that has not been used.
  await expect(async () => {
    await page.getByLabel("Код", { exact: true }).fill(totp(secret, 1));
    await page.keyboard.press("Enter");
    await expect(page.getByLabel("Ім'я")).toBeVisible({ timeout: 1500 });
  }).toPass({ intervals: [8_000], timeout: 50_000 });
  await expect(page.getByLabel("Ім'я")).toHaveValue(MANAGER.name);
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(toast("Дані співробітника оновлено")).toBeVisible();
});

test("a module: look inside, agree, set up, switch on", async () => {
  await page.getByRole("link", { name: "Модулі", exact: true }).click();
  await page.getByRole("link", { name: "Встановити модуль" }).click();
  await page.getByLabel("Пакет модуля, .rcm").setInputFiles(module("flat-rate.rcm"));
  await expect(page.getByRole("heading", { name: "Встановити «Фіксована ціна»?" })).toBeVisible();
  await expect(page.getByText("Рахує вартість доставки")).toBeVisible();
  await expect(page.getByText("Модуль нічого не просить")).toBeVisible();
  await accessible(page, "the consent");
  await page.getByRole("button", { name: "Дозволити й встановити" }).click();
  await expect(page.getByText("Без цієї згоди пакет без підпису не встановиться.")).toBeVisible();
  await page.getByLabel(/встановлюю його без підпису/).check();
  await page.getByRole("button", { name: "Дозволити й встановити" }).click();

  // It waits for the settings, so this is where we are brought to.
  await expect(page).toHaveURL(/\/modules\/acme\.flat-rate\/settings$/);
  await page.getByRole("button", { name: "Увімкнути" }).click();
  await expect(page.getByRole("alert")).toContainText("Модуль ще не готовий до роботи.");
  await page.getByRole("alert").getByRole("button", { name: "Закрити повідомлення" }).click();

  await page.getByLabel("Валюта").fill("гривня");
  await page.getByRole("button", { name: "Додати: Зони" }).click();
  await page.getByLabel("Ціна, копійки").fill("семдесят");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(page.getByLabel("Ціна, копійки")).toHaveAccessibleDescription(/має бути число/);
  await page.getByLabel("Ціна, копійки").fill("7 000");
  await page.getByLabel("Днів, від").fill("1");
  await page.getByLabel("Днів, до").fill("3");
  await page.getByRole("button", { name: "Додати: Країни" }).click();
  await page.getByLabel("Країни: 1", { exact: true }).fill("UA");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(page.getByLabel("Валюта")).toHaveAccessibleDescription(/не відповідає формату/);
  await page.getByLabel("Валюта").fill("UAH");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(toast("Налаштування збережено")).toBeVisible();
  await accessible(page, "settings of the module");

  await page.getByRole("button", { name: "Увімкнути" }).click();
  await expect(toast("Модуль увімкнено")).toBeVisible();
  await page.reload();
  await expect(page.getByLabel("Ціна, копійки")).toHaveValue("7000");
  await expect(page.getByLabel("Країни: 1", { exact: true })).toHaveValue("UA");
});

test("an update shows new permissions, and the previous version can be brought back", async () => {
  const buffer = repack("flat-rate.rcm", {
    manifest: (m) =>
      `${m.replace('version = "0.1.0"', 'version = "0.2.0"')}\n[permissions]\nnet = ["rates.example.com"]\norders = "read"\n"customers.pii" = "to print the name on the parcel"\n`,
    schema: {
      type: "object",
      required: ["currency", "zones"],
      properties: {
        currency: { type: "string", title: "Currency", "x-title": { uk: "Валюта" } },
        zones: { type: "array", title: "Zones", items: { type: "object" } },
        token: { type: "string", title: "Token", "x-title": { uk: "Токен" }, "x-secret": true },
        mode: { type: "string", enum: ["fast", "cheap"], title: "Mode", "x-title": { uk: "Режим" } },
        insured: { type: "boolean", title: "Insured", "x-title": { uk: "Страхувати" } },
        sender: {
          type: "object",
          title: "Sender",
          "x-title": { uk: "Відправник" },
          properties: { city: { type: "string", title: "City", "x-title": { uk: "Місто" } } },
        },
        factor: { type: "number", minimum: 0, maximum: 2, title: "Factor", "x-title": { uk: "Множник" } },
      },
    },
  });
  await page.goto("/admin/modules/install");
  await page.getByLabel("Пакет модуля, .rcm").setInputFiles({ name: "flat-rate-2.rcm", mimeType: "application/zip", buffer });
  await expect(page.getByRole("heading", { name: "Оновити «Фіксована ціна»?" })).toBeVisible();
  await expect(page.getByText("Версія 0.1.0 → 0.2.0")).toBeVisible();
  await expect(page.getByText("Ця версія просить на 3 дозволи більше")).toBeVisible();
  await expect(page.getByText("Надсилатиме й отримуватиме дані: rates.example.com")).toBeVisible();
  await expect(page.getByText("Бачитиме імена, телефони й адреси покупців")).toBeVisible();
  await accessible(page, "the consent to an update");
  await page.getByLabel(/встановлюю його без підпису/).check();
  await page.getByRole("button", { name: "Дозволити й оновити" }).click();
  await expect(toast("Модуль оновлено")).toBeVisible();

  await page.getByRole("main").getByRole("link", { name: "Налаштування", exact: true }).click();
  await page.getByLabel("Токен").fill("very-secret-token");
  await page.getByLabel("Режим").selectOption("cheap");
  await page.getByLabel("Страхувати").check();
  await page.getByLabel("Місто").fill("Київ");
  await page.getByLabel("Множник").fill("1,5");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(toast("Налаштування збережено")).toBeVisible();
  await expect(page.getByText("Збережено. Задля безпеки значення не показуємо.")).toBeVisible();
  await page.reload();
  await expect(page.getByLabel("Режим")).toHaveValue("cheap");
  await expect(page.getByLabel("Множник")).toHaveValue("1.5");
  await expect(page.getByLabel("Місто")).toHaveValue("Київ");
  expect(await page.content()).not.toContain("very-secret-token");
  await page.getByRole("button", { name: "Замінити Токен" }).click();
  await expect(page.getByLabel("Токен")).toHaveValue("");

  await page.getByRole("link", { name: "Огляд" }).click();
  await page
    .getByRole("alertdialog")
    .or(page.getByRole("button", { name: "Повернути попередню" }))
    .first()
    .waitFor();
  await page.getByRole("button", { name: "Повернути попередню" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Повернути попередню" }).click();
  await expect(toast("Знову працює попередня версія")).toBeVisible();
  await expect(page.getByRole("main").getByText("0.1.0")).toBeVisible();
});

test("one store may have a value of its own", async () => {
  await page.goto("/admin/modules/acme.flat-rate/settings");
  const currency = page.getByLabel("Валюта");
  await page.getByLabel("Налаштування для").selectOption({ label: "Посуд" });
  await expect(page.getByText("Спільне значення")).toHaveCount(2);
  await currency.fill("PLN");
  // Another store is another form, so what is typed here must not disappear silently.
  await page.getByLabel("Налаштування для").selectOption({ label: "Усіх магазинів" });
  await page.getByRole("alertdialog").getByRole("button", { name: "Залишитися" }).click();
  await expect(currency).toHaveValue("PLN");
  await page.getByRole("button", { name: "Зберегти" }).click();
  await expect(page.getByText("Власне значення цього магазину")).toHaveCount(1);
  await page.getByLabel("Налаштування для").selectOption({ label: "Усіх магазинів" });
  await expect(currency).toHaveValue("UAH");
  await page.getByLabel("Налаштування для").selectOption({ label: "Посуд" });
  await expect(currency).toHaveValue("PLN");
});

test("removing a module keeps its data, erasing them needs its name", async () => {
  await page.goto("/admin/modules/install");
  await page.getByLabel("Пакет модуля, .rcm").setInputFiles(module("nova-post.rcm"));
  await expect(page.getByText("Надсилатиме й отримуватиме дані: api.novaposhta.ua")).toBeVisible();
  await expect(page.getByText("Модуль бачитиме персональні дані й зможе надсилати їх назовні.")).toBeVisible();
  await page.getByLabel(/встановлюю його без підпису/).check();
  await page.getByRole("button", { name: "Дозволити й встановити" }).click();
  await expect(page.getByLabel("Ключ API")).toBeVisible();
  await page.getByRole("link", { name: "Огляд" }).click();
  await page.getByRole("button", { name: "Видалити" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Видалити" }).click();
  await expect(toast("Модуль видалено")).toBeVisible();
  await page.getByRole("button", { name: "Стерти дані" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel(/введіть id модуля/).fill("nova-post");
  await dialog.getByRole("button", { name: "Стерти дані" }).click();
  await expect(dialog.getByText("Це не id модуля.")).toBeVisible();
  await dialog.getByLabel(/введіть id модуля/).fill("acme.nova-post");
  await dialog.getByRole("button", { name: "Стерти дані" }).click();
  await expect(toast("Дані модуля стерто")).toBeVisible();
  await expect(page.getByRole("main").getByText("acme.nova-post")).toHaveCount(0);
});

test("two people edit the same settings", async () => {
  await page.goto("/admin/settings");
  const days = page.getByLabel("Скільки днів зберігати журнал");
  await days.fill("365");
  const other = await context.newPage();
  await other.goto("/admin/settings");
  await other.getByLabel("Скільки днів зберігати журнал").fill("100");
  await other.getByRole("button", { name: "Зберегти" }).last().click();
  await expect(other.locator("[aria-live=polite]").getByText("Налаштування збережено")).toBeVisible();
  await other.close();

  await page.getByRole("button", { name: "Зберегти" }).last().click();
  const notice = page.getByRole("alert").filter({ hasText: "хтось змінив ці налаштування" });
  await expect(notice).toContainText("730 → 100");
  await expect(days).toHaveValue("365");
  await accessible(page, "a conflict");
  await notice.getByRole("button", { name: "Накласти мої зміни поверх" }).click();
  await page.getByRole("button", { name: "Зберегти" }).last().click();
  await expect(toast("Налаштування збережено")).toBeVisible();
  await page.reload();
  await expect(days).toHaveValue("365");
});

test("files", async () => {
  await page.goto("/admin/files");
  const png = await page.screenshot();
  await page.locator("input[type=file]").setInputFiles([
    { name: "чашка.png", mimeType: "image/png", buffer: png },
    { name: "зле.svg", mimeType: "image/svg+xml", buffer: Buffer.from("<svg/>") },
  ]);
  await expect(page.getByText("Файли такого типу не приймаються.")).toBeVisible();
  await page.getByLabel(/Приватні/).check();
  await page
    .locator("input[type=file]")
    .setInputFiles({ name: "договір.pdf", mimeType: "application/pdf", buffer: Buffer.from("%PDF-1.4\n%%EOF") });
  await page.getByRole("button", { name: /договір\.pdf/ }).click();
  const dialog = page.getByRole("dialog", { name: "договір.pdf" });
  await dialog.getByRole("button", { name: "Отримати тимчасове посилання" }).click();
  const link = await dialog.getByLabel("Адреса").inputValue();
  expect((await context.request.get(link)).status()).toBe(200);
  expect((await context.request.get(link.split("?")[0] ?? "")).status()).toBe(404);
  await dialog.getByRole("button", { name: "Видалити" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Видалити" }).click();
  await expect(toast("Файл видалено")).toBeVisible();
  await expect(page.getByRole("button", { name: /договір\.pdf/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /чашка\.png/ })).toBeVisible();
});

test("a key for another program is shown once", async () => {
  await page.goto("/admin/api-keys/new");
  await page.getByLabel("Назва").fill("Бухгалтерія");
  await page.getByLabel("Бачити магазини").check();
  await page.getByRole("button", { name: "Створити ключ" }).click();
  const key = await page.getByLabel("Ключ", { exact: true }).inputValue();
  const stores = await context.request.get("/api/admin/v1/stores", { headers: { authorization: `Bearer ${key}` } });
  expect(stores.status()).toBe(200);
  await page.getByRole("button", { name: "Ключ скопійовано й збережено" }).click();
  await page.getByRole("button", { name: "Відкликати Бухгалтерія" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Відкликати" }).click();
  await expect(page.getByRole("main").getByText("Відкликано")).toBeVisible();
  expect((await context.request.get("/api/admin/v1/stores", { headers: { authorization: `Bearer ${key}` } })).status()).toBe(401);
});

test("the language can be changed on the go", async () => {
  await page.goto("/admin/");
  await page.getByLabel("Мова").selectOption("en");
  await expect(page.getByRole("heading", { name: `Hello, ${OWNER.name}` })).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await page.reload();
  await page.getByLabel("Language").selectOption("uk");
  await expect(page.getByRole("heading", { name: `Вітаємо, ${OWNER.name}` })).toBeVisible();
});

const SCREENS = [
  "/",
  "/profile",
  "/stores",
  "/stores/new",
  "/files",
  "/staff",
  "/staff/new",
  "/roles",
  "/roles/new",
  "/api-keys",
  "/api-keys/new",
  "/modules",
  "/modules/install",
  "/modules/acme.flat-rate",
  "/modules/acme.flat-rate/settings",
  "/modules/acme.flat-rate/log",
  "/settings",
  "/health",
  "/audit",
  "/nothing-here",
];
for (const colorScheme of ["light", "dark"] as const) {
  test(`every screen is accessible and fits a phone, ${colorScheme} theme`, async () => {
    test.setTimeout(180_000);
    await page.emulateMedia({ colorScheme });
    for (const path of SCREENS) {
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
