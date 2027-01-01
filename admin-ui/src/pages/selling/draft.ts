import type {
  Area,
  Basis,
  ChargeKind,
  ExtraCharge,
  PaymentKind,
  PaymentMethod,
  Selling,
  SellingInput,
  ShippingKind,
  ShippingMethod,
  Tariff,
  When,
} from "../../api/client.gen";
import { compare, isZero, places, plain } from "../../lib/decimal";
import type { FieldErrors } from "../../lib/form";
import { digitsOf } from "../../lib/money";
import { merge, mergeLists } from "../../lib/same";
import { uuid } from "../../lib/uuid";

// How a store sells, while it is being edited: numbers are texts as they are typed, and every line has a key. What is
// hidden now but has been typed before stays here and is left out only when it is sent.

/** By currency, as typed. */
export type Amounts = Record<string, string>;
type Typed = (n: string) => string;

export interface StepDraft {
  key: string;
  from: string;
  amounts: Amounts;
  per_unit: Amounts;
}
export interface AreaDraft {
  key: string;
  /** Everywhere that no other area names. Said aloud, so that a forgotten country does not turn into the whole world. */
  rest: boolean;
  countries: string[];
  /** Only some postcodes of these countries. */
  certain: boolean;
  postcodes: string;
  closed: boolean;
  steps: StepDraft[];
}
export interface TariffDraft {
  by: Basis;
  areas: AreaDraft[];
  free_from: Amounts;
  max_weight: string;
}
export interface WhenDraft {
  from: Amounts;
  below: Amounts;
  countries: string[];
  shippings: string[];
  payments: string[];
}
interface Listed {
  id: string;
  enabled: boolean;
  label: Record<string, string>;
  when: WhenDraft;
}
export interface ShippingDraft extends Listed {
  kind: ShippingKind;
  note: Record<string, string>;
  tax_class: string;
  tariff: TariffDraft;
}
export interface PaymentDraft extends Listed {
  kind: PaymentKind;
  note: Record<string, string>;
  instructions: Record<string, string>;
  hold_days: string;
  /** These three are for the kind `module`: who takes the money, how, and how long the goods wait for it. */
  provider: string;
  method: string;
  hold_minutes: string;
}
/** What the server takes if nothing is written. */
const HOLD_MINUTES = "60";
export interface ExtraDraft extends Listed {
  kind: ChargeKind;
  tax_class: string;
  amounts: Amounts;
  percent: string;
}
export type Shop = Pick<SellingInput, "ask_phone" | "order_prefix" | "tax_abroad" | "price_abroad">;
export interface SellingDraft extends Shop {
  terms_page: string | null;
  shippings: ShippingDraft[];
  payments: PaymentDraft[];
  extras: ExtraDraft[];
}

// ---------- From the server ----------

const typedAll = (all: Amounts | undefined, typed: Typed): Amounts =>
  Object.fromEntries(Object.entries(all ?? {}).map(([c, n]) => [c, typed(n)]));

/** Lines are called by their places, so the same document read twice is the same. New ones get names of their own. */
export function readTariff(t: Tariff, typed: Typed): TariffDraft {
  return {
    by: t.by ?? "flat",
    areas: (t.areas ?? []).map((a, n) => ({
      key: `area${n}`,
      rest: !a.countries?.length,
      countries: a.countries ?? [],
      certain: !!a.postcodes?.length,
      postcodes: (a.postcodes ?? []).join(", "),
      closed: a.closed ?? false,
      steps: (a.steps?.length ? a.steps : [{}]).map((s, i) => ({
        key: `step${i}`,
        from: typed(s.from ?? "0"),
        amounts: typedAll(s.amounts, typed),
        per_unit: typedAll(s.per_unit, typed),
      })),
    })),
    free_from: typedAll(t.free_from, typed),
    max_weight: t.max_weight ? typed(t.max_weight) : "",
  };
}
const readWhen = (w: When | undefined, typed: Typed): WhenDraft => ({
  from: typedAll(w?.from, typed),
  below: typedAll(w?.below, typed),
  countries: w?.countries ?? [],
  shippings: w?.shippings ?? [],
  payments: w?.payments ?? [],
});
export const readShipping = (m: ShippingMethod, typed: Typed): ShippingDraft => ({
  id: m.id,
  kind: m.kind,
  label: m.label,
  note: m.note ?? {},
  tax_class: m.tax_class,
  enabled: m.enabled,
  tariff: readTariff(m.tariff, typed),
  when: readWhen(m.when, typed),
});
export const readPayment = (m: PaymentMethod, typed: Typed): PaymentDraft => ({
  id: m.id,
  kind: m.kind,
  label: m.label,
  note: m.note ?? {},
  instructions: m.instructions ?? {},
  hold_days: m.hold_days ? String(m.hold_days) : "",
  provider: m.provider ?? "",
  method: m.method ?? "",
  hold_minutes: m.hold_minutes ? String(m.hold_minutes) : HOLD_MINUTES,
  enabled: m.enabled,
  when: readWhen(m.when, typed),
});
export const readExtra = (m: ExtraCharge, typed: Typed): ExtraDraft => ({
  id: m.id,
  kind: m.rule.kind,
  label: m.label,
  tax_class: m.tax_class,
  amounts: typedAll(m.rule.amounts, typed),
  percent: m.rule.percent && !isZero(m.rule.percent) ? typed(m.rule.percent) : "",
  enabled: m.enabled,
  when: readWhen(m.rule.when, typed),
});
export function readSelling(s: Selling | SellingInput, typed: Typed): SellingDraft {
  const { ask_phone, order_prefix, tax_abroad, price_abroad, terms_page = null } = s;
  return {
    ...{ ask_phone, order_prefix, tax_abroad, price_abroad, terms_page },
    shippings: s.shippings.map((m) => readShipping(m, typed)),
    payments: s.payments.map((m) => readPayment(m, typed)),
    extras: s.extras.map((m) => readExtra(m, typed)),
  };
}

// ---------- To the server ----------

/** What has been typed in currencies that the store has: an amount in another one could not even be seen. */
const sent = (all: Amounts, currencies: string[]): Amounts =>
  Object.fromEntries(currencies.filter((c) => all[c]?.trim()).map((c) => [c, plain(all[c] ?? "") ?? all[c] ?? ""]));
const nonZero = (all: Amounts) => Object.fromEntries(Object.entries(all).filter(([, n]) => plain(n) === null || !isZero(n)));

export const codesIn = (text: string): string[] =>
  text
    .split(/[,;\n]+/)
    .map((c) => c.trim())
    .filter(Boolean);

/** The one line of a pickup: nobody is asked where they come from. */
export const ofPickup = (t: TariffDraft): number =>
  Math.max(
    0,
    t.areas.findIndex((a) => !a.closed),
  );
const byStart = (a: StepDraft, b: StepDraft) => compare(plain(a.from) ?? "0", plain(b.from) ?? "0");

function areaOf(a: AreaDraft, by: Basis, currencies: string[]): Area {
  const [first, ...more] = a.steps;
  const steps = by === "flat" ? a.steps.slice(0, 1) : first ? [first, ...more.sort(byStart)] : [];
  return {
    countries: a.rest ? [] : a.countries,
    postcodes: a.certain && !a.rest ? codesIn(a.postcodes) : [],
    closed: a.closed,
    steps: a.closed
      ? []
      : steps.map((s, n) => ({
          from: n === 0 ? "0" : (plain(s.from) ?? s.from),
          amounts: sent(s.amounts, currencies),
          per_unit: by === "flat" ? {} : nonZero(sent(s.per_unit, currencies)),
        })),
  };
}
export function tariffOf(t: TariffDraft, kind: ShippingKind, currencies: string[]): Tariff {
  const only = t.areas[ofPickup(t)];
  const areas = kind === "pickup" ? (only ? [{ ...only, rest: true, closed: false }] : []) : t.areas;
  return {
    by: t.by,
    areas: areas.map((a) => areaOf(a, t.by, currencies)),
    free_from: sent(t.free_from, currencies),
    max_weight: t.max_weight.trim() ? (plain(t.max_weight) ?? t.max_weight) : null,
  };
}
const whenOf = (w: WhenDraft, currencies: string[]): When => ({
  ...w,
  from: sent(w.from, currencies),
  below: sent(w.below, currencies),
});
export const shippingOf = ({ tariff, when, ...m }: ShippingDraft, currencies: string[]): ShippingMethod => ({
  ...m,
  tariff: tariffOf(tariff, m.kind, currencies),
  when: whenOf(when, currencies),
});
export function paymentOf(
  { when, instructions, hold_days, provider, method, hold_minutes, ...m }: PaymentDraft,
  currencies: string[],
): PaymentMethod {
  const online = m.kind === "module";
  return {
    ...m,
    when: whenOf(when, currencies),
    // Nobody could see or take back what stays hidden here, and customers would be shown it.
    instructions: online ? {} : instructions,
    hold_days: m.kind === "invoice" && hold_days.trim() ? Number(hold_days) : null,
    hold_minutes: online && hold_minutes.trim() ? Number(hold_minutes) : null,
    provider: online ? provider : null,
    method: online ? method : "",
  };
}
export const extraOf = ({ when, amounts, percent, kind, ...m }: ExtraDraft, currencies: string[]): ExtraCharge => ({
  ...m,
  rule: {
    kind,
    amounts: sent(amounts, currencies),
    percent: percent.trim() ? (plain(percent) ?? percent) : "0",
    when: whenOf(when, currencies),
  },
});
export const inputOf = (d: SellingDraft, currencies: string[]): SellingInput => ({
  ...d,
  order_prefix: d.order_prefix.trim(),
  shippings: d.shippings.map((m) => shippingOf(m, currencies)),
  payments: d.payments.map((m) => paymentOf(m, currencies)),
  extras: d.extras.map((m) => extraOf(m, currencies)),
});

/** Without ways that have been deleted since then: nobody can see them in the form, so nobody could take them off. */
export function onlyKnown<T extends { when: WhenDraft }>(d: T, shippings: { id: string }[], payments: { id: string }[]): T {
  const known = (ids: string[], all: { id: string }[]) => ids.filter((id) => all.some((x) => x.id === id));
  return { ...d, when: { ...d.when, shippings: known(d.when.shippings, shippings), payments: known(d.when.payments, payments) } };
}

// ---------- New ones ----------

export const newStep = (from = ""): StepDraft => ({ key: uuid(), from, amounts: {}, per_unit: {} });
export const newArea = (countries: string[]): AreaDraft => ({
  key: uuid(),
  rest: false,
  countries,
  certain: false,
  postcodes: "",
  closed: false,
  steps: [newStep("0")],
});
const ALWAYS: WhenDraft = { from: {}, below: {}, countries: [], shippings: [], payments: [] };
export const newShipping = (country: string | null | undefined, tax_class: string): ShippingDraft => ({
  id: uuid(),
  kind: "branch",
  label: {},
  note: {},
  tax_class,
  enabled: true,
  tariff: { by: "flat", areas: [newArea(country ? [country] : [])], free_from: {}, max_weight: "" },
  when: ALWAYS,
});
export const newPayment = (): PaymentDraft => ({
  id: uuid(),
  kind: "cod",
  label: {},
  note: {},
  instructions: {},
  hold_days: "",
  provider: "",
  method: "",
  hold_minutes: HOLD_MINUTES,
  enabled: true,
  when: ALWAYS,
});
export const newExtra = (tax_class: string): ExtraDraft => ({
  id: uuid(),
  kind: "handling",
  label: {},
  tax_class,
  amounts: {},
  percent: "",
  enabled: true,
  when: ALWAYS,
});

// ---------- Mistakes ----------

export interface Words {
  required: string;
  bad_number: string;
  bad_percent: string;
  bad_range: string;
  /** Names those that are wrong. */
  badCodes: (codes: string) => string;
  /** A country that another line already has. */
  twice: (country: string) => string;
  restTwice: string;
  nowhere: string;
  sameStep: string;
  prefix: string;
  /** How long the goods may wait for a payment. */
  minutes: string;
}
export interface Rules {
  currencies: string[];
  /** Of the store: a name is asked for in it. */
  language: string;
  country: (code: string) => string;
  words: Words;
}

/** The same that the server takes for postcodes: `79000`, `79*`, `01001..04999`. */
export function isPostcode(pattern: string): boolean {
  const bare = (p: string) => p.replace(/[^\p{L}\p{N}]/gu, "").toUpperCase();
  const whole = (p: string) => bare(p) !== "" && /^[\p{L}\p{N} -]+$/u.test(p);
  const cut = pattern.indexOf("..");
  if (pattern.length > 40) return false;
  if (cut < 0) return whole(pattern.replace(/\*$/, ""));
  const [a, b] = [pattern.slice(0, cut), pattern.slice(cut + 2)];
  return whole(a) && whole(b) && bare(a).length === bare(b).length && bare(a) <= bare(b);
}

function checkAmounts(all: Amounts, at: string, r: Rules, zero: boolean): FieldErrors {
  return Object.fromEntries(
    r.currencies.flatMap((c) => {
      const typed = all[c]?.trim();
      const n = typed ? plain(typed) : "1";
      return n === null || places(n) > digitsOf(c) || (!zero && isZero(n)) ? [[`${at}.${c}`, r.words.bad_number]] : [];
    }),
  );
}
const isFilled = (all: Amounts, r: Rules) => r.currencies.some((c) => all[c]?.trim());

function checkWhen(w: WhenDraft, r: Rules): FieldErrors {
  const wrong = { ...checkAmounts(w.from, "when.from", r, false), ...checkAmounts(w.below, "when.below", r, false) };
  for (const c of r.currencies) {
    const [from, below] = [plain(w.from[c] ?? ""), plain(w.below[c] ?? "")];
    if (from && below && compare(from, below) >= 0) wrong[`when.below.${c}`] = r.words.bad_range;
  }
  return wrong;
}
const checkLabel = (label: Record<string, string>, r: Rules): FieldErrors =>
  Object.values(label).some((v) => v.trim()) ? {} : { [`label.${r.language}`]: r.words.required };

export function checkTariff(t: TariffDraft, kind: ShippingKind, r: Rules): FieldErrors {
  const wrong: FieldErrors = {};
  const { words } = r;
  const pickup = kind === "pickup";
  const named = new Set<string>();
  let rest = false;
  for (const [n, a] of t.areas.entries()) {
    const at = `areas.${n}`;
    if (pickup && n !== ofPickup(t)) continue;
    if (!pickup) {
      if (a.rest) {
        if (rest) wrong[`${at}.countries`] = words.restTwice;
        rest = true;
      } else {
        if (!a.countries.length) wrong[`${at}.countries`] = words.required;
        if (!a.certain) {
          const again = a.countries.find((c) => named.has(c));
          if (again) wrong[`${at}.countries`] = words.twice(r.country(again));
          for (const c of a.countries) named.add(c);
        } else {
          const codes = codesIn(a.postcodes);
          const bad = codes.filter((c) => !isPostcode(c));
          if (!codes.length) wrong[`${at}.postcodes`] = words.required;
          if (bad.length) wrong[`${at}.postcodes`] = words.badCodes(bad.slice(0, 3).join(", "));
        }
      }
      if (a.closed) continue;
    }
    const starts: string[] = [];
    for (const [i, s] of a.steps.entries()) {
      const step = `${at}.steps.${i}`;
      if (t.by === "flat" && i > 0) break;
      if (i > 0) {
        const from = plain(s.from);
        if (from === null || isZero(from) || places(from) > 3) wrong[`${step}.from`] = words.bad_number;
        else if (starts.some((x) => compare(x, from) === 0)) wrong[`${step}.from`] = words.sameStep;
        else starts.push(from);
      }
      if (!isFilled(s.amounts, r)) wrong[`${step}.amounts`] = words.required;
      Object.assign(wrong, checkAmounts(s.amounts, `${step}.amounts`, r, true));
      if (t.by !== "flat") Object.assign(wrong, checkAmounts(s.per_unit, `${step}.per_unit`, r, true));
    }
  }
  if (!pickup && t.areas.every((a) => a.closed)) wrong.areas = words.nowhere;
  Object.assign(wrong, checkAmounts(t.free_from, "free_from", r, false));
  if (t.max_weight.trim()) {
    const n = plain(t.max_weight);
    if (n === null || isZero(n) || places(n) > 3) wrong.max_weight = words.bad_number;
  }
  return wrong;
}
/** Names of fields are those of the server inside of one way of delivery, so its mistakes come to the same places. */
export const checkShipping = (d: ShippingDraft, r: Rules): FieldErrors => ({
  ...checkLabel(d.label, r),
  ...Object.fromEntries(Object.entries(checkTariff(d.tariff, d.kind, r)).map(([k, v]) => [`tariff.${k}`, v])),
  ...checkWhen(d.when, r),
});
export function checkPayment(d: PaymentDraft, r: Rules): FieldErrors {
  const wrong = { ...checkLabel(d.label, r), ...checkWhen(d.when, r) };
  const within = (typed: string, least: number, most: number) =>
    !typed.trim() || (/^\d{1,4}$/.test(typed.trim()) && Number(typed) >= least && Number(typed) <= most);
  if (d.kind === "invoice" && !within(d.hold_days, 1, 365)) wrong.hold_days = r.words.bad_number;
  if (d.kind === "module") {
    if (!d.provider || !d.method) wrong.provider = r.words.required;
    if (!within(d.hold_minutes, 30, 1440)) wrong.hold_minutes = r.words.minutes;
  }
  return wrong;
}
export function checkExtra(d: ExtraDraft, r: Rules): FieldErrors {
  const wrong = { ...checkLabel(d.label, r), ...checkAmounts(d.amounts, "rule.amounts", r, true) };
  const percent = d.percent.trim() ? plain(d.percent) : "0";
  if (percent === null || Number(percent) > 100 || places(percent) > 4) wrong["rule.percent"] = r.words.bad_percent;
  else if (!isFilled(d.amounts, r) && isZero(percent)) wrong["rule.amounts"] = r.words.required;
  for (const [k, v] of Object.entries(checkWhen(d.when, r))) wrong[`rule.${k}`] = v;
  return wrong;
}
export const checkShop = (d: SellingDraft, words: Words): FieldErrors =>
  /^[\p{L}\p{N}\-_/]{0,10}$/u.test(d.order_prefix.trim()) ? {} : { order_prefix: words.prefix };

/** Where a mistake is: `payments.1.when.from.UAH` is `when.from.UAH` of the second way to pay. */
export const LISTS = ["shippings", "payments", "extras"] as const;
export type ListName = (typeof LISTS)[number];
export function placeOf(errors: FieldErrors): { list: ListName; index: number; inside: FieldErrors } | null {
  for (const key of Object.keys(errors)) {
    const [list, index] = key.split(".");
    const known = LISTS.find((l) => l === list);
    if (!known || !index) continue;
    const at = `${known}.${index}.`;
    const inside = Object.entries(errors).flatMap(([k, v]) => (k.startsWith(at) ? [[k.slice(at.length), v]] : []));
    return { list: known, index: Number(index), inside: Object.fromEntries(inside) };
  }
  return null;
}

/** Somebody else has saved another document meanwhile. Ways that only one of us has touched stay as that one left them. */
export function mergeSelling(base: SellingDraft, mine: SellingDraft, theirs: SellingDraft): SellingDraft {
  const list = <T extends Listed>(a: T[], b: T[], c: T[]): T[] => {
    const wrap = (all: T[]) => all.map((item) => ({ key: item.id, id: item.id as string | null, item }));
    return mergeLists(wrap(a), wrap(b), wrap(c)).map((x) => x.item);
  };
  return {
    ...merge(base, mine, theirs),
    shippings: list(base.shippings, mine.shippings, theirs.shippings),
    payments: list(base.payments, mine.payments, theirs.payments),
    extras: list(base.extras, mine.extras, theirs.extras),
  };
}
