import type { Messages } from "..";
import { plurals } from "../format";

const n = plurals("uk");

const controls: Messages["controls"] = {
  nothingFound: "Нічого не знайдено",
  more: (count) => `І ще ${count}. Введіть частину назви.`,
  clear: "Очистити",
  remove: (name) => `Прибрати: ${name}`,
  move: (name) => `Перемістити: ${name}`,
  moveHint: "Перетягніть або натискайте стрілки",
  position: (at, all) => `Тепер ${at} з ${all}`,
  fold: "Згорнути",
  unfold: "Розгорнути",
  textLanguage: "Мова текстів",
  notFilled: "не заповнено",
  hasMistake: "є помилка",

  media: {
    title: "Виберіть фото",
    fromLibrary: "З медіатеки",
    library: "Усі зображення",
    upload: "Завантажити",
    nothingChosen: "Виберіть хоча б одне",
    chosen: (c) => n(c, { one: "Додати # фото", few: "Додати # фото", many: "Додати # фото", other: "Додати # фото" }),
    empty: "У медіатеці ще немає зображень. Завантажте перше.",
    failed: (c) =>
      n(c, {
        one: "# файл не завантажився.",
        few: "# файли не завантажилися.",
        many: "# файлів не завантажилися.",
        other: "# файлу не завантажилося.",
      }),
  },

  editor: {
    toolbar: "Оформлення",
    style: "Стиль абзацу",
    styles: { p: "Текст", h2: "Заголовок", h3: "Підзаголовок", h4: "Малий заголовок" },
    bold: "Жирний",
    italic: "Курсив",
    strike: "Закреслений",
    bullets: "Маркований список",
    numbers: "Нумерований список",
    quote: "Цитата",
    link: "Посилання",
    image: "Зображення",
    table: "Таблиця",
    undo: "Скасувати дію",
    redo: "Повернути дію",
    clean: "Прибрати оформлення",
    linkTitle: "Посилання",
    linkAddress: "Адреса",
    linkHint: "https://example.com, /contacts, електронна пошта або номер телефону",
    linkBad: "Це не схоже на адресу.",
    linkRemove: "Прибрати посилання",
    imageAlt: "Що на зображенні",
    imageAltHint: "Для людей, які його не бачать, і для пошукових систем",
    imageEdit: "Описати зображення",
    tableTools: "Таблиця",
    rowAdd: "Додати рядок",
    rowDelete: "Видалити рядок",
    columnAdd: "Додати стовпець",
    columnDelete: "Видалити стовпець",
    header: "Рядок заголовків",
    tableDelete: "Видалити таблицю",
  },
};
export default controls;
