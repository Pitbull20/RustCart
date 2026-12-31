import type { Messages } from "../../i18n";
import type { Format } from "../../i18n/format";
import { named } from "../../lib/describe";

/** `name:uk` → «Назва, українська». The second part is a language, a currency or the code of an option. */
export function meaningOf(column: string, t: Messages, f: Format): string {
  const [kind = "", ...rest] = column.split(":");
  const name = named(t.imports.meanings, kind);
  const last = rest.at(-1);
  if (!last) return name;
  if (["name", "summary", "description", "meta_title", "meta_description", "address"].includes(kind))
    return `${name}, ${f.language(last)}`;
  return `${name}, ${rest.join(", ")}`;
}

const NUMBERS = /^((old_)?price:|weight_g$|(length|width|height)_mm$)/;
/**
 * A cell as the import understands it, see docs/csv.md. An empty text is a value that has to be removed, and nothing at
 * all means "leave it". `1.234` may be read in two ways, so it gets one more zero, and a text that a spreadsheet would
 * run as a formula gets an apostrophe.
 */
export function cellOf(column: string, text: string | undefined): string {
  if (text === undefined) return "";
  if (text === "") return "-";
  if (NUMBERS.test(column)) return /^[1-9]\d*\.\d{3}$/.test(text) ? `${text}0` : text;
  return /^[=+\-@\t\r]/.test(text) ? `'${text}` : text;
}

const needsQuotes = /[";\r\n]/;
/** Semicolons, because the file is going to be opened in Excel, and the mark at the beginning, for it to see the encoding. */
export function csvOf(lines: string[][]): string {
  const cell = (s: string) => (needsQuotes.test(s) ? `"${s.replaceAll('"', '""')}"` : s);
  return `\ufeff${lines.map((l) => l.map(cell).join(";")).join("\r\n")}\r\n`;
}
export function saveFile(name: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: "text/csv;charset=utf-8" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  // Not at once: the browser may not have started to read it yet.
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** A file that can be imported as it is: this is checked by a test. */
export function sampleOf({ sample: { headers: h, rows: r } }: Messages["imports"]): string {
  return csvOf([
    [h.product, h.sku, h.name, h.price, h.old, h.brand, h.categories, h.weight],
    ["1", "MUG-1", r.mug, "249,90", "299,90", r.brand, r.dishes, "350"],
    ["2", "TEAPOT-1", r.teapot, "780", "", r.brand, r.teapots, "620"],
  ]);
}
