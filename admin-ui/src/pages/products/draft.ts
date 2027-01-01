import type { AttributeValue, CatalogMeta, Product, ProductChanges, ProductText } from "../../api/client.gen";
import { plain } from "../../lib/decimal";
import { changed, merge, mergeLists, same } from "../../lib/same";
import { addressChanges, readAddresses } from "../catalog/addresses";
import { readTexts, type Texts, textChanges } from "../catalog/texts";
import { oneVariant, readVariant, type VariantDraft, variantBody, withoutLost } from "./variants/draft";

// What the form of a product holds. Numbers are kept as they are typed and are turned into the form of the server
// only when they are sent.

export type ProductTexts = Required<ProductText>;
const NO_TEXT: ProductTexts = { name: "", summary: "", description_html: "", meta_title: "", meta_description: "" };

export interface ProductDraft {
  translations: Texts<ProductTexts>;
  addresses: Record<string, string>;
  status: string;
  kind: string;
  brand_id: string | null;
  tax_class_id: string;
  min_qty: string;
  qty_step: string;
  max_qty: string;
  stores: string[];
  categories: string[];
  media: string[];
  attributes: Record<string, AttributeValue>;
  options: string[];
  variants: VariantDraft[];
  relations: Record<string, string[]>;
  tags: Record<string, string[]>;
}
/** Why another product is offered, in the order of the form. */
export const RELATIONS = ["accessory", "related", "upsell", "cross_sell"];
type Typed = (n: string, digits?: number) => string;
/** By the time of sending it has been checked, so it is a number. */
const number = (typed: string) => plain(typed) ?? typed;

/** A thing that is sold by the piece. */
const usual = (meta: CatalogMeta) => ({
  kind: "physical",
  tax_class_id: meta.tax_classes[0]?.id ?? "",
  min_qty: "1",
  qty_step: "1",
  max_qty: "",
});
export const isUsual = (p: ProductDraft, meta: CatalogMeta) => same({ ...p, ...usual(meta) }, p);

export function emptyProduct(meta: CatalogMeta, stores: string[]): ProductDraft {
  return {
    ...usual(meta),
    translations: readTexts(meta.languages, {}, NO_TEXT),
    addresses: readAddresses({}, meta.languages),
    status: "active",
    brand_id: null,
    stores,
    categories: [],
    media: [],
    attributes: {},
    options: [],
    variants: [oneVariant()],
    relations: lists(RELATIONS),
    tags: lists(meta.languages),
  };
}
export function readProduct(p: Product, meta: CatalogMeta, typed: Typed): ProductDraft {
  const attributes = Object.entries(p.attributes).map(([id, a]) => [
    id,
    a.kind === "number" ? { ...a, value: typed(a.value) } : a,
  ]);
  return {
    translations: readTexts(meta.languages, p.translations, NO_TEXT),
    addresses: readAddresses(p.addresses, meta.languages),
    status: p.status,
    kind: p.kind,
    brand_id: p.brand_id ?? null,
    tax_class_id: p.tax_class_id,
    min_qty: typed(p.min_qty),
    qty_step: typed(p.qty_step),
    max_qty: typed(p.max_qty ?? ""),
    stores: p.stores,
    categories: p.categories,
    media: p.media,
    attributes: Object.fromEntries(attributes),
    options: p.options,
    variants: p.variants.map((v) => readVariant(v, meta.currencies, typed)),
    relations: lists(RELATIONS, p.relations),
    tags: lists(meta.languages, p.tags),
  };
}
const lists = (keys: string[], given: Record<string, string[]> = {}) => Object.fromEntries(keys.map((k) => [k, given[k] ?? []]));

/** Only what has been touched. Variants always go as a whole list, this is how the server wants them. */
export function changesOf(edits: Partial<ProductDraft>, base: ProductDraft, languages: string[]): ProductChanges {
  const { translations, addresses, attributes, options, variants, min_qty, qty_step, max_qty, relations, tags, ...rest } = edits;
  const out: ProductChanges = rest;
  if (min_qty !== undefined) out.min_qty = number(min_qty);
  if (qty_step !== undefined) out.qty_step = number(qty_step);
  if (max_qty !== undefined) out.max_qty = max_qty.trim() ? number(max_qty) : null;
  if (translations) out.translations = textChanges(translations, base.translations);
  if (addresses) out.addresses = addressChanges(addresses, base.addresses);
  if (attributes) out.attributes = attributeChanges(attributes, base.attributes, languages);
  if (relations) out.relations = changed(relations, base.relations) as Record<string, string[]>;
  if (tags) out.tags = changed(tags, base.tags) as Record<string, string[]>;
  if (options) out.options = options;
  if (variants) out.variants = variants.map(variantBody);
  return out;
}

/** `null` takes a characteristic away; so does one that has been added and left empty. */
function attributeChanges(now: ProductDraft["attributes"], base: ProductDraft["attributes"], languages: string[]) {
  const ids = [...new Set([...Object.keys(now), ...Object.keys(base)])].filter((id) => !same(now[id], base[id]));
  return Object.fromEntries(ids.map((id) => [id, attributeBody(now[id], languages)]));
}
export function attributeBody(a: AttributeValue | undefined, languages: string[]): AttributeValue | null {
  if (!a) return null;
  switch (a.kind) {
    case "text": {
      const said = Object.entries(a.value).filter(([l, v]) => languages.includes(l) && v.trim());
      return said.length ? { ...a, value: Object.fromEntries(said) } : null;
    }
    case "number":
      return a.value.trim() ? { ...a, value: number(a.value) } : null;
    case "date":
      return a.value ? a : null;
    case "enum":
      return a.value.length ? a : null;
    default:
      return a;
  }
}

/** My edits over what somebody else has saved meanwhile. */
export function mergeProducts(base: ProductDraft, mine: ProductDraft, theirs: ProductDraft): ProductDraft {
  const out = merge(base, mine, theirs);
  // Variants only make sense together with the options that they are made of.
  if (!same(mine.options, theirs.options)) {
    if (same(mine.options, base.options)) return { ...out, options: theirs.options, variants: theirs.variants };
    const alive = new Set(theirs.variants.map((v) => v.id));
    return { ...out, options: mine.options, variants: mine.variants.map((v) => (alive.has(v.id) ? v : { ...v, id: null })) };
  }
  return { ...out, variants: withoutLost(mergeLists(base.variants, mine.variants, theirs.variants), out.media) };
}
