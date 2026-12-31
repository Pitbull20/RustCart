import type { BaseCurrency, Variant, VariantInput } from "../../../api/client.gen";
import { plain } from "../../../lib/decimal";
import { newKey } from "../../catalog/values";

export interface PriceDraft {
  amount: string;
  compare_at: string;
}
export const SIZES = ["weight_g", "length_mm", "width_mm", "height_mm"] as const;
export type Size = (typeof SIZES)[number];

export interface VariantDraft extends Record<Size, string> {
  key: string;
  /** `null` until it is saved. */
  id: string | null;
  sku: string;
  /** One value of every option of the product, in the same order. */
  values: string[];
  status: string;
  codes: Record<string, string>;
  prices: Record<string, PriceDraft>;
  media: string[];
}
/** Such a variant may only be removed or given other values by those who may change prices. */
export const isPriced = (v: VariantDraft) => Object.values(v.prices).some((p) => p.amount.trim());

export const NO_PRICE: PriceDraft = { amount: "", compare_at: "" };

export const oneVariant = (): VariantDraft => ({
  key: newKey(),
  id: null,
  sku: "",
  values: [],
  status: "active",
  codes: {},
  prices: {},
  media: [],
  weight_g: "",
  length_mm: "",
  width_mm: "",
  height_mm: "",
});

export function readVariant(v: Variant, currencies: BaseCurrency[], typed: (n: string, digits?: number) => string): VariantDraft {
  const prices = Object.entries(v.prices).map(([currency, p]) => {
    const digits = currencies.find((c) => c.code === currency)?.exponent;
    return [currency, { amount: typed(p.amount, digits), compare_at: typed(p.compare_at ?? "", digits) }];
  });
  const { id, sku, values, status, codes, media } = v;
  const sizes = Object.fromEntries(SIZES.map((s) => [s, typed(v[s] ?? "")])) as Record<Size, string>;
  return { key: id, id, sku, values, status, codes, media, prices: Object.fromEntries(prices), ...sizes };
}

const orNull = (typed: string) => (typed.trim() ? (plain(typed) ?? typed) : null);
export function variantBody(v: VariantDraft): VariantInput {
  const { id, sku, values, status, media } = v;
  const prices = Object.entries(v.prices).flatMap(([currency, p]) => {
    const amount = orNull(p.amount);
    return amount === null ? [] : [[currency, { amount, compare_at: orNull(p.compare_at) }]];
  });
  const codes = Object.entries(v.codes).filter(([, code]) => code.trim());
  return {
    id,
    sku: sku.trim() || null,
    values,
    status,
    media,
    codes: Object.fromEntries(codes),
    prices: Object.fromEntries(prices),
    ...Object.fromEntries(SIZES.map((s) => [s, orNull(v[s])])),
  };
}

/**
 * A variant can only be shown on a picture that the product has. The same list if nothing has been lost: otherwise the
 * form would think that it has been edited.
 */
export function withoutLost(variants: VariantDraft[], media: string[]): VariantDraft[] {
  if (!variants.some((v) => v.media.some((id) => !media.includes(id)))) return variants;
  return variants.map((v) => ({ ...v, media: v.media.filter((id) => media.includes(id)) }));
}
