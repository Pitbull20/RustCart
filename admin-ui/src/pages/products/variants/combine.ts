import { newKey } from "../../catalog/values";
import type { VariantDraft } from "./draft";

/** The server does not accept more. */
export const MAX_VARIANTS = 500;

/** An option of the product with the values that have been chosen for it. */
export interface Axis {
  option: string;
  values: string[];
}
export interface Combined {
  variants: VariantDraft[];
  /** How many of them did not exist. */
  fresh: number;
  /** Variants that are going to disappear. */
  gone: number;
  /** Combinations that could have been there before but were not: somebody has removed them. */
  absent: number;
}

export const countOf = (axes: Axis[]) => axes.reduce((n, a) => n * a.values.length, 1);

/** Every value of the first option with every value of the second one, and so on. */
function combinations(axes: Axis[]): string[][] {
  return axes.reduce<string[][]>((all, a) => all.flatMap((c) => a.values.map((v) => [...c, v])), [[]]);
}
const signature = (values: string[]) => [...values].sort().join();

/**
 * Makes a variant of every combination and keeps those that exist, with their identifiers, SKUs and prices: orders and
 * other programs refer to them. When an option is added, the present variant becomes the first of its combinations and
 * is a pattern for the rest; when one is removed, the first of those that have become equal stays. `before` are the
 * options that the existing variants are made of. Without `withPrices` new variants have none: not everybody may set them.
 */
export function combine(
  axes: Axis[],
  before: string[],
  existing: VariantDraft[],
  { withAbsent = false, withPrices = true } = {},
): Combined {
  const kept = new Set(axes.flatMap((a) => a.values));
  const had = new Set(existing.flatMap((v) => v.values));
  // Among values of the options that stay. The rest of the values mean nothing any more.
  const old = existing.map((v) => ({ v, values: v.values.filter((x) => kept.has(x)) }));
  const exact = new Map<string, VariantDraft>();
  for (const { v, values } of old) {
    if (values.length === axes.length && !exact.has(signature(values))) exact.set(signature(values), v);
  }
  // The number of options has changed, or a value has been taken away.
  const partial = old.filter(({ values }) => values.length < axes.length);
  const used = new Set<string>();
  const out: Combined = { variants: [], fresh: 0, gone: 0, absent: 0 };
  // With the same options as before, a combination of old values that is not there was removed on purpose.
  const sameOptions = before.length === axes.length && axes.every((a) => before.includes(a.option));

  for (const values of combinations(axes)) {
    const own = exact.get(signature(values));
    if (own) {
      used.add(own.key);
      out.variants.push({ ...own, values });
      continue;
    }
    if (sameOptions && values.every((x) => had.has(x))) {
      out.absent += 1;
      if (!withAbsent) continue;
    }
    // A value that has been taken away does not leave a pattern: its variant has to go.
    const pattern = sameOptions ? undefined : partial.find((p) => p.values.every((x) => values.includes(x)))?.v;
    const free = pattern && !used.has(pattern.key);
    if (pattern && free) {
      used.add(pattern.key);
      out.variants.push({ ...pattern, values });
    } else {
      out.fresh += 1;
      out.variants.push(copyOf(pattern ?? nearest(values, existing), values, withPrices));
    }
  }
  out.gone = existing.filter((v) => !used.has(v.key)).length;
  return out;
}

/** The one that has the most in common: a new size most often costs as much as others of the same colour. */
function nearest(values: string[], existing: VariantDraft[]): VariantDraft | undefined {
  const common = (v: VariantDraft) => v.values.filter((x) => values.includes(x)).length;
  return existing.reduce<VariantDraft | undefined>((best, v) => (!best || common(v) > common(best) ? v : best), undefined);
}
/** Price and size are probably the same; codes and pictures belong to exactly one variant. */
function copyOf(v: VariantDraft | undefined, values: string[], withPrices: boolean): VariantDraft {
  const { weight_g = "", length_mm = "", width_mm = "", height_mm = "" } = v ?? {};
  return {
    key: newKey(),
    id: null,
    sku: "",
    values,
    status: "active",
    codes: {},
    prices: (withPrices && v?.prices) || {},
    media: [],
    weight_g,
    length_mm,
    width_mm,
    height_mm,
  };
}

/** The first variant becomes the whole product. */
export const withoutOptions = (existing: VariantDraft[]): VariantDraft[] =>
  existing.slice(0, 1).map((v) => ({ ...v, values: [], status: "active" }));

/** What the variants are made of now, in the order in which values are met. */
export const axesOf = (options: string[], variants: VariantDraft[]): Axis[] =>
  options.map((option, n) => ({ option, values: [...new Set(variants.flatMap((v) => v.values[n] ?? []))] }));
