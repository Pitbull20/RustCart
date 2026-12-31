import { expect, test } from "vitest";
import { axesOf, combine, countOf, withoutOptions } from "./combine";
import { oneVariant, type VariantDraft } from "./draft";

const variant = (id: string, values: string[], price = "100"): VariantDraft => ({
  ...oneVariant(),
  key: id,
  id,
  sku: id.toUpperCase(),
  values,
  codes: { ean: `code-${id}` },
  prices: { UAH: { amount: price, compare_at: "" } },
});
const size = (...values: string[]) => ({ option: "size", values });
const color = (...values: string[]) => ({ option: "color", values });
const both = ["size", "color"];
const short = (all: VariantDraft[]) => all.map((v) => `${v.values.join("/")}=${v.id ?? "new"}`);

test("a simple product becomes the first of the variants", () => {
  const r = combine([size("s", "m"), color("red", "blue")], [], [variant("a", [], "250")]);
  expect(short(r.variants)).toEqual(["s/red=a", "s/blue=new", "m/red=new", "m/blue=new"]);
  expect([r.fresh, r.gone, r.absent]).toEqual([3, 0, 0]);
  expect(
    r.variants.map((v) => v.prices.UAH?.amount),
    "the price is the same",
  ).toEqual(["250", "250", "250", "250"]);
  expect(
    r.variants.map((v) => v.sku),
    "the SKU is not",
  ).toEqual(["A", "", "", ""]);
  expect(r.variants[1]?.codes).toEqual({});
  expect(new Set(r.variants.map((v) => v.key)).size).toBe(4);
});

test("existing variants keep their identifiers when a value is added", () => {
  const old = [variant("a", ["s", "red"], "10"), variant("b", ["m", "red"], "20")];
  const r = combine([size("s", "m", "l"), color("red")], both, old);
  expect(short(r.variants)).toEqual(["s/red=a", "m/red=b", "l/red=new"]);
  const wider = combine([size("s", "m"), color("red", "blue")], both, old);
  expect(
    wider.variants.map((v) => v.prices.UAH?.amount),
    "as in the same size",
  ).toEqual(["10", "10", "20", "20"]);
});

test("removed values take their variants away", () => {
  const old = [variant("a", ["s"]), variant("b", ["m"]), variant("c", ["l"])];
  const r = combine([size("l", "s")], ["size"], old);
  expect(short(r.variants)).toEqual(["l=c", "s=a"]);
  expect([r.fresh, r.gone]).toEqual([0, 1]);
});

test("a new option splits every variant, a removed one joins them", () => {
  const old = [variant("a", ["s"], "10"), variant("b", ["m"], "20")];
  const split = combine([size("s", "m"), color("red", "blue")], ["size"], old);
  expect(short(split.variants)).toEqual(["s/red=a", "s/blue=new", "m/red=b", "m/blue=new"]);
  expect(split.variants.map((v) => v.prices.UAH?.amount)).toEqual(["10", "10", "20", "20"]);
  const joined = combine([size("s", "m")], both, split.variants);
  expect(short(joined.variants)).toEqual(["s=a", "m=b"]);
  expect(joined.gone).toBe(2);
});

test("who may not set prices makes variants without them", () => {
  const r = combine([size("s", "m")], ["size"], [variant("a", ["s"], "10")], { withPrices: false });
  expect(r.variants.map((v) => v.prices.UAH?.amount)).toEqual(["10", undefined]);
});

test("one option instead of another is still the same product", () => {
  const r = combine([color("red", "blue")], ["size"], [variant("a", ["s"]), variant("b", ["m"])]);
  expect(short(r.variants)).toEqual(["red=a", "blue=new"]);
  expect([r.fresh, r.gone, r.absent]).toEqual([1, 1, 0]);
});

test("combinations removed by hand do not come back by themselves", () => {
  const old = [variant("a", ["s", "red"]), variant("b", ["s", "blue"]), variant("c", ["m", "red"])];
  const axes = [size("s", "m", "l"), color("red", "blue")];
  const r = combine(axes, both, old);
  expect(short(r.variants)).toEqual(["s/red=a", "s/blue=b", "m/red=c", "l/red=new", "l/blue=new"]);
  expect(r.absent).toBe(1);
  expect(short(combine(axes, both, old, { withAbsent: true }).variants)).toContain("m/blue=new");
});

test("options in another order are the same options", () => {
  const old = [variant("a", ["s", "red"]), variant("b", ["m", "red"])];
  const r = combine([color("red"), size("s", "m")], both, old);
  expect(short(r.variants)).toEqual(["red/s=a", "red/m=b"]);
  expect([r.fresh, r.gone]).toEqual([0, 0]);
});

test("back to a simple product", () => {
  const old = [{ ...variant("a", ["s"]), status: "hidden" }, variant("b", ["m"])];
  expect(withoutOptions(old).map((v) => [v.id, v.values, v.status])).toEqual([["a", [], "active"]]);
  expect(axesOf(["size", "color"], [variant("a", ["s", "red"]), variant("b", ["m", "red"])])).toEqual([
    size("s", "m"),
    color("red"),
  ]);
  expect(countOf([size("s", "m", "l"), color("red", "blue")])).toBe(6);
  expect(countOf([size(), color("red")])).toBe(0);
});
