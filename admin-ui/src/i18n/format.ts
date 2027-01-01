import { places } from "../lib/decimal";
import { digitsOf, fromMinor } from "../lib/money";
import type { Lang } from ".";

/** The way of writing dates of the person's own region, if the browser speaks the same language: en-GB rather than en. */
function region(lang: Lang): string {
  return globalThis.navigator?.languages?.find((l) => l.split("-")[0] === lang) ?? lang;
}

const UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;
const SPANS = [
  ["day", 86_400],
  ["hour", 3_600],
  ["minute", 60],
  ["second", 1],
] as const;

export function format(lang: Lang) {
  const locale = region(lang);
  const dateTime = new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" });
  const date = new Intl.DateTimeFormat(locale, { dateStyle: "long" });
  const time = new Intl.DateTimeFormat(locale, { timeStyle: "medium" });
  const relative = new Intl.RelativeTimeFormat(lang, { numeric: "auto" });
  const clock = new Intl.DateTimeFormat(locale, { timeStyle: "short" });
  const near = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short" });
  const far = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric" });
  const number = new Intl.NumberFormat(locale);
  const list = new Intl.ListFormat(lang, { type: "conjunction" });
  const regions = new Intl.DisplayNames(lang, { type: "region" });
  const point = number.formatToParts(0.5).find((p) => p.type === "decimal")?.value ?? ".";
  /** Whole amounts go without `.00`, and nothing is hidden by rounding. */
  const money = (currency: string, digits: number) => {
    const usual = digitsOf(currency);
    return new Intl.NumberFormat(locale, {
      style: "currency",
      currency,
      minimumFractionDigits: usual,
      maximumFractionDigits: Math.max(usual, digits),
      trailingZeroDisplay: "stripIfInteger",
    });
  };
  /** The largest unit that fits at least once. */
  const span = (seconds: number) => {
    const [unit, size] = SPANS.find(([, s]) => Math.abs(seconds) >= s) ?? SPANS[3];
    return { unit, n: Math.round(seconds / size) };
  };
  const amount = (n: string, currency: string) => money(currency, places(n)).format(n as `${number}`);
  return {
    number: (n: number) => number.format(n),
    dateTime: (at: string | Date) => dateTime.format(new Date(at)),
    date: (at: string | Date) => date.format(new Date(at)),
    time: (at: string | Date) => time.format(new Date(at)),
    ago(at: string | Date, now = Date.now()) {
      const { unit, n } = span((new Date(at).getTime() - now) / 1000);
      return relative.format(n, unit);
    },
    /** "today, 11:44": for lists that are looked through by day. */
    when(at: string | Date, now = new Date()) {
      const d = new Date(at);
      const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
      const ago = Math.round((day(now) - day(d)) / 86_400_000);
      const date =
        ago === 0 || ago === 1 ? relative.format(-ago, "day") : (d.getFullYear() === now.getFullYear() ? near : far).format(d);
      return `${date}, ${clock.format(d)}`;
    },
    /** "in 30 seconds": languages change the words after a preposition, so it cannot be put together from parts. */
    ahead(seconds: number) {
      const { unit, n } = span(seconds);
      return relative.format(n, unit);
    },
    duration(seconds: number) {
      const { unit, n } = span(seconds);
      return new Intl.NumberFormat(lang, { style: "unit", unit, unitDisplay: "long" }).format(n);
    },
    bytes(n: number) {
      const i = n < 1 ? 0 : Math.min(Math.floor(Math.log10(n) / 3), UNITS.length - 1);
      const options = { style: "unit", unit: UNITS[i], unitDisplay: "short", maximumFractionDigits: 1 } as const;
      return new Intl.NumberFormat(lang, options).format(n / 1000 ** i);
    },
    list: (items: string[]) => list.format(items),
    /** Amounts are strings, and the browser formats strings without turning them into binary fractions. */
    money: amount,
    /** The same for sums of orders, which come in the smallest units of the currency. */
    minor: (units: number, currency: string) => amount(fromMinor(units, currency), currency),
    moneyRange: (min: string, max: string, currency: string) =>
      money(currency, Math.max(places(min), places(max))).formatRange(min as `${number}`, max as `${number}`),
    /** The way a person would type it: `149.9` → `149,90`. A fraction has at least `digits` digits. */
    typed(n: string, digits = 0) {
      const [whole = "", fraction = ""] = n.split(".");
      return fraction ? whole + point + fraction.padEnd(digits, "0") : whole;
    },
    language: (code: string) => new Intl.DisplayNames(lang, { type: "language" }).of(code) ?? code,
    currency: (code: string) => new Intl.DisplayNames(lang, { type: "currency" }).of(code) ?? code,
    country: (code: string) => regions.of(code) ?? code,
    compare: new Intl.Collator(lang).compare,
  };
}
export type Format = ReturnType<typeof format>;

/** Picks the right form for a number; `#` stands for the number itself. */
export function plurals(lang: Lang) {
  const rules = new Intl.PluralRules(lang);
  const number = new Intl.NumberFormat(lang);
  return (n: number, forms: Partial<Record<Intl.LDMLPluralRule, string>> & { other: string }) =>
    (forms[rules.select(n)] ?? forms.other).replace("#", number.format(n));
}
