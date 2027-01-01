import { expect, test } from "vitest";
import type { Tariff } from "../../api/client.gen";
import { type Around, extraSummary, providerOf, tariffSummary, whenSummary } from "./summary";

const around: Around = {
  currency: "UAH",
  f: { money: (n, c) => `${n} ${c === "UAH" ? "₴" : c}`, country: (c) => c, number: String, typed: (n) => n },
  words: {
    free: "безкоштовно",
    from: (x) => `від ${x}`,
    rest: "решта світу",
    everywhere: "усюди",
    others: (n) => `і ще ${n}`,
    codes: (c, p) => `${c} (${p})`,
    manyCodes: (c, n) => `${c} (індексів: ${n})`,
    closed: "не веземо",
    freeFrom: (x) => `безкоштовно від ${x}`,
    upTo: (x) => `до ${x} кг`,
    whenFrom: (x) => `від ${x}`,
    whenBelow: (x) => `менше ${x}`,
    onlyIn: (x) => `лише ${x}`,
    onlyWith: (x) => `лише з ${x}`,
  },
};
const flat = (UAH: string) => [{ from: "0", amounts: { UAH } }];
const say = (t: Tariff, pickup = false) => tariffSummary(t, pickup, around);

test("a tariff in one line", () => {
  expect(
    say({
      areas: [
        { countries: ["UA"], steps: flat("120") },
        { countries: ["PL", "DE"], steps: flat("450") },
      ],
    }),
  ).toBe("UA — 120 ₴; PL, DE — 450 ₴");
  const steps = [...flat("70"), { from: "2", amounts: { UAH: "100" } }];
  expect(say({ by: "weight", areas: [{ countries: ["UA"], steps }], free_from: { UAH: "3000" }, max_weight: "30" })).toBe(
    "UA — від 70 ₴; безкоштовно від 3000 ₴; до 30 кг",
  );
  // One step may grow too.
  expect(say({ by: "weight", areas: [{ steps: [{ from: "0", amounts: { UAH: "70" }, per_unit: { UAH: "5" } }] }] })).toBe(
    "усюди — від 70 ₴",
  );
});
test("places that are left out, and the rest of the world", () => {
  const closed = { countries: ["UA"], postcodes: ["95*", "96*"], closed: true };
  expect(say({ areas: [{ countries: ["UA"], steps: flat("70") }, closed, { steps: flat("900") }] })).toBe(
    "UA — 70 ₴; UA (95*, 96*) — не веземо; решта світу — 900 ₴",
  );
  expect(say({ areas: [{ countries: ["UA"], postcodes: ["1", "2", "3", "4"], steps: flat("5") }] })).toBe(
    "UA (індексів: 4) — 5 ₴",
  );
  expect(say({ areas: [{ countries: ["A", "B", "C", "D", "E"], steps: flat("5") }] })).toBe("A, B, C і ще 2 — 5 ₴");
});
test("nothing to pay, and another currency", () => {
  expect(say({ areas: [{ steps: flat("0") }] }, true)).toBe("безкоштовно");
  expect(say({ areas: [{ countries: ["DE"], steps: [{ from: "0", amounts: { EUR: "9" } }] }] })).toBe("DE — 9 EUR");
  expect(say({ areas: [{ countries: ["DE"], steps: [{ from: "0", amounts: {} }] }] })).toBe("DE");
});
test("conditions", () => {
  const nameOf = (id: string) => ({ s1: "Пошта", p1: "Рахунок" })[id];
  expect(whenSummary({}, nameOf, around)).toEqual([]);
  const when = { from: { UAH: "500" }, below: { UAH: "900" }, countries: ["UA"], shippings: ["s1", "gone"], payments: ["p1"] };
  expect(whenSummary(when, nameOf, around)).toEqual(["від 500 ₴", "менше 900 ₴", "лише UA", "лише з Пошта", "лише з Рахунок"]);
  const rule = { kind: "payment" as const, amounts: { UAH: "30" }, percent: "2", when: { payments: ["p1"] } };
  expect(extraSummary({ rule }, nameOf, around)).toBe("30 ₴ + 2%, лише з Рахунок");
});

test("who takes the money online, and whether they can", () => {
  const stripe = {
    id: "rustcart.stripe",
    name: { en: "Stripe" },
    methods: { card: { en: "Card", uk: "Картка" } },
    listens: true,
    hook: "https://shop.example/hooks/rustcart.stripe/s",
  };
  const way = { provider: "rustcart.stripe", method: "card" };
  expect(providerOf(way, [stripe], "uk")).toMatchObject({ name: "Stripe — Картка", broken: false });
  expect(providerOf(way, [{ ...stripe, trouble: "it does not take UAH" }], "en")).toMatchObject({
    name: "Stripe — Card",
    broken: true,
  });
  expect(providerOf({ ...way, method: "bank" }, [stripe], "en")).toMatchObject({ name: "Stripe — bank", broken: true });
  expect(providerOf(way, [], "uk")).toMatchObject({ name: "rustcart.stripe", broken: true });
  // Until the list has come nobody knows, and nothing is marked.
  expect(providerOf(way, undefined, "uk").broken).toBe(false);
});
