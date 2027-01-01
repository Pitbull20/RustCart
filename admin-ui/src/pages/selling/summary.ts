import type { Choice, ExtraCharge, Step, Tariff, When } from "../../api/client.gen";
import { type Lang, localized } from "../../i18n";
import type { Format } from "../../i18n/format";
import { compare, isZero } from "../../lib/decimal";

// What a way of delivery, a way to pay or a charge is about, in one line of a list.

export interface SummaryWords {
  free: string;
  from: (sum: string) => string;
  rest: string;
  everywhere: string;
  /** After a few names. */
  others: (count: string) => string;
  codes: (countries: string, codes: string) => string;
  manyCodes: (countries: string, count: string) => string;
  closed: string;
  freeFrom: (sum: string) => string;
  upTo: (kilograms: string) => string;
  whenFrom: (sum: string) => string;
  whenBelow: (sum: string) => string;
  onlyIn: (countries: string) => string;
  onlyWith: (names: string) => string;
}
export interface Around {
  /** The main currency of the store: one amount is enough for a line. */
  currency: string;
  f: Pick<Format, "money" | "country" | "number" | "typed">;
  words: SummaryWords;
}
const NAMES = 3;
const CODES = 3;

const named = (names: string[], { f, words }: Around) =>
  names.length > NAMES + 1
    ? `${names.slice(0, NAMES).join(", ")} ${words.others(f.number(names.length - NAMES))}`
    : names.join(", ");
const countries = (codes: string[], a: Around) => named(codes.map(a.f.country), a);

/** In the main currency, or in any other if there is none in it. */
function amountIn(all: Record<string, string> | undefined, a: Around): [amount: string, currency: string] | null {
  const currency = all?.[a.currency] ? a.currency : Object.keys(all ?? {})[0];
  const amount = currency && all?.[currency];
  return amount ? [amount, currency] : null;
}

/** The cheapest it may be, and whether it may be dearer. */
function priceOf(steps: Step[], a: Around): string {
  const all = steps.flatMap((s) => {
    const sum = amountIn(s.amounts, a);
    return sum ? [sum] : [];
  });
  const first = all[0];
  if (!first) return "";
  const same = all.filter(([, c]) => c === first[1]);
  const [least] = same.reduce((x, y) => (compare(y[0], x[0]) < 0 ? y : x));
  const grows = steps.some((s) => Object.values(s.per_unit ?? {}).some((n) => !isZero(n)));
  const varies = grows || same.some(([n]) => compare(n, least) !== 0);
  if (!varies && isZero(least)) return a.words.free;
  const sum = a.f.money(least, first[1]);
  return varies ? a.words.from(sum) : sum;
}

/** «Україна — від 70 ₴; Польща, Німеччина — 450 ₴; безкоштовно від 3 000 ₴» */
export function tariffSummary(t: Tariff, pickup: boolean, a: Around): string {
  const { words, f } = a;
  const areas = t.areas ?? [];
  const parts = areas.map(({ countries: where = [], postcodes = [], closed, steps = [] }) => {
    const price = closed ? words.closed : priceOf(steps, a);
    if (pickup) return price;
    const names = where.length ? countries(where, a) : areas.length > 1 ? words.rest : words.everywhere;
    const place = !postcodes.length
      ? names
      : postcodes.length > CODES
        ? words.manyCodes(names, f.number(postcodes.length))
        : words.codes(names, postcodes.join(", "));
    return price ? `${place} — ${price}` : place;
  });
  const free = amountIn(t.free_from, a);
  if (free) parts.push(words.freeFrom(f.money(...free)));
  if (t.max_weight) parts.push(words.upTo(f.typed(t.max_weight)));
  return parts.filter(Boolean).join("; ");
}

/** Every condition in a few words; nothing if there are none. `nameOf` knows ways of delivery and ways to pay. */
export function whenSummary(w: When | undefined, nameOf: (id: string) => string | undefined, a: Around): string[] {
  const { words, f } = a;
  const names = (ids: string[] | undefined) => (ids ?? []).flatMap((id) => nameOf(id) ?? []);
  const [from, below] = [amountIn(w?.from, a), amountIn(w?.below, a)];
  const [ships, pays] = [names(w?.shippings), names(w?.payments)];
  return [
    from && words.whenFrom(f.money(...from)),
    below && words.whenBelow(f.money(...below)),
    w?.countries?.length && words.onlyIn(countries(w.countries, a)),
    ships.length && words.onlyWith(named(ships, a)),
    pays.length && words.onlyWith(named(pays, a)),
  ].filter((x): x is string => !!x);
}

/** Who takes the money of a way to pay, as the owner calls them, and whether nobody can pay that way now. */
export function providerOf({ provider, method }: { provider: string; method: string }, all: Choice[] | undefined, lang: Lang) {
  const choice = all?.find((c) => c.id === provider);
  const words = choice?.methods[method];
  const names = choice ? [localized(choice.name, lang) ?? provider, localized(words, lang) ?? method] : [provider];
  return {
    choice,
    name: names.filter(Boolean).join(" — "),
    // Until the list has come nobody knows.
    broken: !!all && (!words || !!choice?.trouble),
  };
}

export function extraSummary({ rule }: Pick<ExtraCharge, "rule">, nameOf: (id: string) => string | undefined, a: Around): string {
  const sum = amountIn(rule.amounts, a);
  const percent = rule.percent && !isZero(rule.percent) ? `${a.f.typed(rule.percent)}%` : "";
  const price = [sum && a.f.money(...sum), percent].filter(Boolean).join(" + ");
  return [price, ...whenSummary(rule.when, nameOf, a)].filter(Boolean).join(", ");
}
