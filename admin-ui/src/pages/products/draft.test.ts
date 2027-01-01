import { expect, test } from "vitest";
import type { CatalogMeta, Product } from "../../api/client.gen";
import { format } from "../../i18n/format";
import uk from "../../i18n/uk";
import { checkProduct } from "./check";
import { changesOf, mergeProducts, type ProductDraft, readProduct } from "./draft";
import { addTags } from "./tags";

const meta: CatalogMeta = {
  languages: ["uk", "en"],
  main_language: "uk",
  currencies: [{ code: "UAH", exponent: 2, prices_include_tax: true }],
  tax_classes: [{ id: "tax", name: "Standard" }],
};
const variant = (id: string, amount: string, media: string[] = []) => ({
  id,
  sku: id.toUpperCase(),
  values: [`size-${id}`],
  status: "active",
  codes: {},
  prices: { UAH: { amount, compare_at: null } },
  media,
  weight_g: "180.5",
});
const product: Product = {
  id: "p",
  kind: "physical",
  status: "active",
  brand_id: null,
  tax_class_id: "tax",
  min_qty: "1",
  qty_step: "0.1",
  max_qty: null,
  translations: { uk: { name: "Чай", summary: "" }, pl: { name: "Herbata" } },
  addresses: { uk: "chai", pl: "herbata" },
  stores: ["s"],
  categories: [],
  media: ["one", "two"],
  videos: [],
  attributes: { power: { kind: "number", value: "1.5" }, care: { kind: "text", value: { uk: "Прати" } } },
  options: ["size"],
  variants: [variant("a", "149.9", ["one"]), variant("b", "10.005")],
  relations: { related: ["x"] },
  tags: { uk: ["літо"], pl: ["lato"] },
  created_at: "",
  updated_at: "",
  version: 3,
};
const read = (p = product) => readProduct(p, meta, format("uk").typed);
const edit = (change: (d: ProductDraft) => Partial<ProductDraft>, from = read()) => ({ ...from, ...change(from) });
const changes = (d: ProductDraft, base = read()) => {
  const touched = Object.entries(d).filter(([k, v]) => v !== base[k as keyof ProductDraft]);
  return changesOf(Object.fromEntries(touched), base, meta.languages);
};
const price = (d: ProductDraft, n: number, amount: string) =>
  d.variants.map((v, i) => (i === n ? { ...v, prices: { UAH: { amount, compare_at: "" } } } : v));

test("numbers are shown as people write them and go back as the server wants them", () => {
  const d = read();
  expect(d.variants[0]?.prices.UAH).toEqual({ amount: "149,90", compare_at: "" });
  expect([d.qty_step, d.variants[0]?.weight_g]).toEqual(["0,1", "180,5"]);
  const sent = changes(edit((x) => ({ variants: price(x, 0, "1 200,50"), max_qty: "5,5" })));
  expect(sent.max_qty).toBe("5.5");
  expect(sent.variants?.map((v) => v.prices?.UAH?.amount)).toEqual(["1200.50", "10.005"]);
  expect(sent.variants?.[0]).toMatchObject({ id: "a", weight_g: "180.5", length_mm: null });
});

test("only what has been touched is sent", () => {
  const base = read();
  const texts = { ...base.translations, en: { ...base.translations.en, name: "Tea" } } as ProductDraft["translations"];
  // Texts in Polish, which no store speaks any more, are not even in the form, so they stay.
  expect(
    Object.keys(
      changes(
        edit(() => ({ translations: texts })),
        base,
      ).translations ?? {},
    ),
  ).toEqual(["en"]);
  const attributes = { power: { kind: "number", value: " " } } as ProductDraft["attributes"];
  expect(
    changes(
      edit(() => ({ attributes })),
      base,
    ).attributes,
  ).toEqual({ power: null, care: null });
});

test("an address is sent only for the language where it has been edited", () => {
  const base = read();
  expect(base.addresses).toEqual({ uk: "chai", en: "" });
  const sent = (addresses: Record<string, string>) =>
    changes(
      edit(() => ({ addresses })),
      base,
    ).addresses;
  expect(sent({ uk: "chai", en: "tea" })).toEqual({ en: "tea" });
  expect(sent({ uk: "", en: "" })).toEqual({ uk: null });
  // Another name alone must not look like a written address: the address of a draft follows the name.
  const named = { ...base.translations, uk: { ...base.translations.uk, name: "Чай чорний" } } as ProductDraft["translations"];
  expect(
    changes(
      edit(() => ({ translations: named })),
      base,
    ).addresses,
  ).toEqual({});
});

test("all mistakes are found at once, and untouched prices are not touched", () => {
  const d = edit((x) => ({ variants: price(x, 0, "дорого"), min_qty: "0", max_qty: "0,5" }));
  expect(Object.keys(checkProduct(d, meta, uk, read())).sort()).toEqual(["min_qty", "variants.0.prices.UAH.amount"]);
  // The second price has three digits after the point: it came from an import and nobody has changed it.
  expect(checkProduct(read(), meta, uk, read())).toEqual({});
  expect(Object.keys(checkProduct(read(), meta, uk))).toEqual(["variants.1.prices.UAH.amount"]);
});

test("edits of two people come together", () => {
  const base = read();
  const mine = edit((x) => ({ variants: price(x, 0, "99") }));
  const theirs = read({ ...product, status: "draft", media: ["two"], variants: [variant("a", "149.9"), variant("b", "20")] });
  const both = mergeProducts(base, mine, theirs);
  expect([both.status, both.media]).toEqual(["draft", ["two"]]);
  expect(both.variants.map((v) => v.prices.UAH?.amount)).toEqual(["99", "20"]);
  expect(both.variants[0]?.media, "the picture is gone").toEqual([]);
});

test("variants of another set of options are not mixed", () => {
  const theirs = read({ ...product, options: ["color"], variants: [variant("c", "5")] });
  const mine = edit((x) => ({ variants: price(x, 0, "99"), status: "archived" }));
  const both = mergeProducts(read(), mine, theirs);
  expect([both.status, both.options, both.variants.map((v) => v.id)]).toEqual(["archived", ["color"], ["c"]]);
  const other = edit((x) => ({ options: ["size", "color"], variants: x.variants }));
  // Mine is the set, but variants that they have deleted have to be made anew.
  expect(mergeProducts(read(), other, theirs).variants.map((v) => v.id)).toEqual([null, null]);
});
test("only the reasons and languages that have been touched are sent", () => {
  const d = read();
  expect(d.relations).toEqual({ accessory: [], related: ["x"], upsell: [], cross_sell: [] });
  const relations = { ...d.relations, accessory: ["y"] };
  const tags = { ...d.tags, uk: addTags(["літо"], " Літо, на  дачу,, ") };
  expect(changesOf({ relations, tags }, d, meta.languages)).toEqual({
    relations: { accessory: ["y"] },
    tags: { uk: ["літо", "на дачу"] },
  });
});
