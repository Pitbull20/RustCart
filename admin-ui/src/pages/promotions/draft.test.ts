import { describe, expect, it } from "vitest";
import en from "../../i18n/en";
import uk from "../../i18n/uk";
import { checkPromotion, inputOf, NEW, readPromotion, stateOf } from "./draft";

const typed = (n: string) => n.replace(".", ",");
const words = { required: "required", bad_number: "number", bad_percent: "percent" };
const draft = (change = {}) => ({ ...readPromotion(NEW, typed), name: "x", label: { uk: "Знижка" }, percent: "10", ...change });

describe("a promotion in the form", () => {
  it("comes back as it was", () => {
    const saved = {
      name: "Літо",
      label: { uk: "Літо" },
      status: "active",
      requires_code: true,
      code: "ЛІТО",
      effect: { kind: "amount" as const, amounts: { UAH: "50.5" } },
      conditions: {
        min_total: { UAH: "1000" },
        min_qty: null,
        goods: { products: [], categories: ["a"], brands: [] },
        except: { products: ["b"], categories: [], brands: [] },
      },
      alone: true,
      priority: 3,
      starts_at: null,
      ends_at: "2027-02-01T00:00:00Z",
      limit_total: 100,
      limit_per_customer: null,
      stores: [],
    };
    const d = readPromotion(saved, typed);
    expect(d.amounts.UAH).toBe("50,5");
    expect(inputOf(d)).toEqual(saved);
  });
  it("forgets what does not matter any more", () => {
    const d = draft({
      certain: false,
      goods: { products: ["x"], categories: [], brands: [] },
      amounts: { UAH: "5" },
    });
    const input = inputOf(d);
    expect(inputOf(draft({ code: "OLD" })).code, "it waits while the promotion works by itself").toBe("OLD");
    expect(input.conditions?.goods).toEqual({ products: [], categories: [], brands: [] });
    expect(input.effect).toEqual({ kind: "percent", percent: "10" });
  });
  it("keeps ways of delivery that are free", () => {
    const effect = { kind: "free_delivery" as const, methods: ["a", "b"] };
    const d = readPromotion({ ...NEW, effect }, typed);
    expect(inputOf(d).effect).toEqual(effect);
    expect(inputOf({ ...d, alone: true }).alone, "it does not compete with anything").toBe(false);
    expect(readPromotion({ ...NEW, effect: { kind: "free_delivery" } }, typed).methods).toEqual([]);
    expect(checkPromotion(draft({ kind: "free_delivery", percent: "" }), "uk", words)).toEqual({});
  });
  it("tells about mistakes before the server does", () => {
    const wrong = (change: object) => Object.keys(checkPromotion(draft(change), "uk", words));
    expect(wrong({})).toEqual([]);
    expect(wrong({ name: " ", label: {} })).toEqual(["name", "label.uk"]);
    expect(wrong({ percent: "101" })).toEqual(["effect.percent"]);
    expect(wrong({ percent: "0" })).toEqual(["effect.percent"]);
    expect(wrong({ kind: "amount" })).toEqual(["effect.amounts"]);
    expect(wrong({ kind: "each", amounts: { UAH: "x", EUR: "" } })).toEqual(["effect.amounts.UAH"]);
    expect(wrong({ kind: "free", take: "2", free: "2" })).toEqual(["effect.take"]);
    expect(wrong({ requires_code: true, certain: true, limit_total: "1.5" })).toEqual([
      "code",
      "conditions.goods",
      "limit_total",
    ]);
    // None of the stores must not turn into all of them, and a strange number into nothing.
    expect(wrong({ chosen: true, stores: [] })).toEqual(["stores"]);
    expect(inputOf(draft({ chosen: false, stores: ["a"] })).stores).toEqual([]);
    for (const priority of ["1,5", "abc", "1001"]) expect(wrong({ priority })).toEqual(["priority"]);
    expect([wrong({ priority: "-5" }), inputOf(draft({ priority: "-5" })).priority]).toEqual([[], -5]);
  });
  it("has a name for every field, to be told what somebody else has changed", () => {
    for (const { codes } of [uk, en] as { codes: { fields: object } }[])
      expect(Object.keys(draft()).filter((k) => !(k in codes.fields))).toEqual([]);
  });
  it("waits for its day", () => {
    const now = Date.parse("2027-01-10T00:00:00Z");
    expect(stateOf({ status: "draft", ends_at: "2020-01-01T00:00:00Z" }, now)).toBe("draft");
    expect(stateOf({ status: "active" }, now)).toBe("active");
    expect(stateOf({ status: "active", starts_at: "2027-01-11T00:00:00Z" }, now)).toBe("notYet");
    expect(stateOf({ status: "active", ends_at: "2027-01-10T00:00:00Z" }, now)).toBe("over");
  });
});
