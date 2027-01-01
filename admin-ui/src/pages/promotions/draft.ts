import type { Effect, Promotion, PromotionInput, Selection } from "../../api/client.gen";
import { isZero, places, plain } from "../../lib/decimal";
import type { FieldErrors } from "../../lib/form";

export type Kind = Effect["kind"];
export const KINDS: Kind[] = ["percent", "amount", "each", "free", "free_delivery"];

/** As it is typed: every number is a text until it is saved. */
export interface PromotionDraft {
  name: string;
  label: Record<string, string>;
  status: string;
  requires_code: boolean;
  code: string;
  kind: Kind;
  percent: string;
  amounts: Record<string, string>;
  take: string;
  free: string;
  /** Ways of delivery that are free. None of them means all. */
  methods: string[];
  min_total: Record<string, string>;
  min_qty: string;
  /** For certain goods only. */
  certain: boolean;
  /** In certain stores only. */
  chosen: boolean;
  goods: Required<Selection>;
  except: Required<Selection>;
  alone: boolean;
  priority: string;
  starts_at: string | null;
  ends_at: string | null;
  limit_total: string;
  limit_per_customer: string;
  stores: string[];
}
const selection = (s?: Selection): Required<Selection> => ({
  products: s?.products ?? [],
  categories: s?.categories ?? [],
  brands: s?.brands ?? [],
});
const isEmpty = (s: Selection) => !s.products?.length && !s.categories?.length && !s.brands?.length;
const count = (n: number | null | undefined) => (n == null ? "" : String(n));

export const NEW: PromotionInput = { status: "active", effect: { kind: "percent", percent: "" } };

/** `typed` writes a number the way people write it. */
export function readPromotion(p: PromotionInput | Promotion, typed: (n: string) => string): PromotionDraft {
  const e = p.effect ?? { kind: "percent" as const, percent: "" };
  const all = (m: Record<string, string> = {}) => Object.fromEntries(Object.entries(m).map(([c, n]) => [c, typed(n)]));
  const c = p.conditions ?? {};
  return {
    name: p.name ?? "",
    label: p.label ?? {},
    status: p.status ?? "draft",
    requires_code: p.requires_code ?? false,
    code: p.code ?? "",
    kind: e.kind,
    percent: e.kind === "percent" ? typed(e.percent) : "",
    amounts: e.kind === "amount" || e.kind === "each" ? all(e.amounts) : {},
    take: e.kind === "free" ? String(e.take) : "3",
    free: e.kind === "free" ? String(e.free) : "1",
    methods: e.kind === "free_delivery" ? (e.methods ?? []) : [],
    min_total: all(c.min_total),
    min_qty: c.min_qty ? typed(c.min_qty) : "",
    certain: !isEmpty(c.goods ?? {}),
    chosen: !!p.stores?.length,
    goods: selection(c.goods),
    except: selection(c.except),
    alone: p.alone ?? false,
    priority: p.priority ? String(p.priority) : "",
    starts_at: p.starts_at ?? null,
    ends_at: p.ends_at ?? null,
    limit_total: count(p.limit_total),
    limit_per_customer: count(p.limit_per_customer),
    stores: p.stores ?? [],
  };
}
/** Only currencies with an amount. */
const amounts = (all: Record<string, string>) =>
  Object.fromEntries(
    Object.entries(all)
      .filter(([, n]) => n.trim())
      .map(([c, n]) => [c, plain(n) ?? n]),
  );
const whole = (n: string) => (n.trim() ? Number(n) : null);

export function effectOf(d: PromotionDraft): Effect {
  switch (d.kind) {
    case "percent":
      return { kind: "percent", percent: plain(d.percent) ?? "0" };
    case "free":
      return { kind: "free", take: Number(d.take), free: Number(d.free) };
    case "free_delivery":
      return { kind: "free_delivery", methods: d.methods };
    default:
      return { kind: d.kind, amounts: amounts(d.amounts) };
  }
}
export function inputOf(d: PromotionDraft): PromotionInput {
  return {
    name: d.name,
    label: d.label,
    status: d.status,
    requires_code: d.requires_code,
    // An empty one gives the code away, so that another promotion can have it.
    code: d.code.trim(),
    effect: effectOf(d),
    conditions: {
      min_total: amounts(d.min_total),
      min_qty: d.min_qty.trim() ? plain(d.min_qty) : null,
      goods: d.certain ? d.goods : selection(),
      except: d.except,
    },
    // Free delivery gets along with everything.
    alone: d.alone && d.kind !== "free_delivery",
    priority: Number(d.priority.trim().replace("−", "-")) || 0,
    starts_at: d.starts_at,
    ends_at: d.ends_at,
    limit_total: whole(d.limit_total),
    limit_per_customer: whole(d.limit_per_customer),
    stores: d.chosen ? d.stores : [],
  };
}

interface Words {
  required: string;
  bad_number: string;
  bad_percent: string;
}
/** Names of fields are those of the server, so its mistakes come to the same places. */
export function checkPromotion(d: PromotionDraft, main: string, words: Words): FieldErrors {
  const wrong: FieldErrors = {};
  const number = (at: string, typed: string, digits = 2) => {
    const n = plain(typed);
    if (n === null || isZero(n) || places(n) > digits) wrong[at] = words.bad_number;
  };
  const natural = (at: string, typed: string) => {
    if (typed.trim() && !/^[1-9]\d{0,8}$/.test(typed.trim())) wrong[at] = words.bad_number;
  };
  if (!d.name.trim()) wrong.name = words.required;
  if (!Object.values(d.label).some((v) => v.trim())) wrong[`label.${main}`] = words.required;
  if (d.requires_code && !d.code.trim()) wrong.code = words.required;
  if (d.kind === "percent") {
    const n = plain(d.percent);
    if (n === null || isZero(n) || Number(n) > 100) wrong["effect.percent"] = words.bad_percent;
  }
  if (d.kind === "amount" || d.kind === "each") {
    const typed = Object.entries(d.amounts).filter(([, n]) => n.trim());
    if (!typed.length) wrong["effect.amounts"] = words.required;
    for (const [c, n] of typed) number(`effect.amounts.${c}`, n);
  }
  if (d.kind === "free") {
    const [take, free] = [Number(d.take), Number(d.free)];
    if (!(Number.isInteger(take) && Number.isInteger(free) && free >= 1 && take > free && take <= 100))
      wrong["effect.take"] = words.bad_number;
  }
  for (const [c, n] of Object.entries(d.min_total)) if (n.trim()) number(`conditions.min_total.${c}`, n);
  if (d.min_qty.trim()) number("conditions.min_qty", d.min_qty, 3);
  if (d.certain && isEmpty(d.goods)) wrong["conditions.goods"] = words.required;
  if (d.chosen && !d.stores.length) wrong.stores = words.required;
  if (d.priority.trim() && !/^[-−]?(\d{1,3}|1000)$/.test(d.priority.trim())) wrong.priority = words.bad_number;
  natural("limit_total", d.limit_total);
  natural("limit_per_customer", d.limit_per_customer);
  return wrong;
}
/** Which state it is really in: one that is switched on may still be waiting for its day. */
export function stateOf(p: { status: string; starts_at?: string | null; ends_at?: string | null }, now = Date.now()) {
  if (p.status !== "active") return p.status as "draft" | "archived";
  if (p.ends_at && Date.parse(p.ends_at) <= now) return "over";
  return p.starts_at && Date.parse(p.starts_at) > now ? "notYet" : "active";
}
