import type { CatalogMeta } from "../../api/client.gen";
import type { Messages } from "../../i18n";
import { compare, isZero, places, plain } from "../../lib/decimal";
import type { FieldErrors } from "../../lib/form";
import { same } from "../../lib/same";
import { checkNames } from "../catalog/texts";
import type { ProductDraft } from "./draft";
import { SIZES, type VariantDraft } from "./variants/draft";

/** How exact the server is. More digits would be refused. */
const PLACES = { weight_g: 3, length_mm: 2, width_mm: 2, height_mm: 2, qty: 3, attribute: 6 };

/**
 * Mistakes in numbers, all at once and with the same paths as those of the server. The server checks everything again,
 * but it stops at the first one, and correcting fifty prices one by one is no pleasure.
 *
 * `saved` is what is on the server. Prices that came from an import may be more exact than people write them, and as
 * long as they are not touched, they are fine.
 */
export function checkProduct(
  p: ProductDraft,
  { main_language: main, currencies }: Pick<CatalogMeta, "main_language" | "currencies">,
  t: Messages,
  saved?: ProductDraft,
): FieldErrors {
  const out = checkNames(p.translations, main, t.codes.errors.required);
  const number = (at: string, typed: string, digits: number): string | null => {
    if (!typed.trim()) return null;
    const n = plain(typed);
    if (n === null) out[at] = t.codes.errors.bad_number;
    else if (places(n) > digits) out[at] = t.products.selling.tooPrecise(digits);
    return n;
  };
  const quantity = (at: "min_qty" | "qty_step" | "max_qty") => {
    const n = number(at, p[at], PLACES.qty);
    if (n !== null && isZero(n)) out[at] = t.products.page.notZero;
    else if (n === null && at !== "max_qty") out[at] ??= t.codes.errors.required;
    return n;
  };
  const min = quantity("min_qty");
  const max = quantity("max_qty");
  quantity("qty_step");
  if (min && max && compare(max, min) < 0) out.max_qty = t.products.page.maxTooSmall;

  const checkPrices = (v: VariantDraft, at: string) => {
    const before = saved?.variants.find((x) => x.key === v.key)?.prices;
    for (const [currency, price] of Object.entries(v.prices)) {
      if (same(price, before?.[currency])) continue;
      const { amount, compare_at } = price;
      const digits = currencies.find((c) => c.code === currency)?.exponent ?? 2;
      const [now, old] = [
        number(`${at}.prices.${currency}.amount`, amount, digits),
        number(`${at}.prices.${currency}.compare_at`, compare_at, digits),
      ];
      if (old && !amount.trim()) out[`${at}.prices.${currency}.amount`] = t.codes.errors.required;
      if (now && old && compare(old, now) <= 0) out[`${at}.prices.${currency}.compare_at`] = t.codes.errors.old_price_is_lower;
    }
  };
  p.variants.forEach((v, n) => {
    const at = `variants.${n}`;
    checkPrices(v, at);
    for (const s of SIZES) number(`${at}.${s}`, v[s], PLACES[s]);
  });
  for (const [id, a] of Object.entries(p.attributes)) {
    if (a.kind === "number") number(`attributes.${id}`, a.value, PLACES.attribute);
  }
  return out;
}
