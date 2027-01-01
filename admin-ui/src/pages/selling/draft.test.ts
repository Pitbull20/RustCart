import { describe, expect, it } from "vitest";
import type { SellingInput, ShippingMethod, Tariff } from "../../api/client.gen";
import {
  checkExtra,
  checkPayment,
  checkShipping,
  checkTariff,
  inputOf,
  isPostcode,
  mergeSelling,
  newArea,
  newExtra,
  newPayment,
  newShipping,
  newStep,
  onlyKnown,
  paymentOf,
  placeOf,
  type Rules,
  readSelling,
  readShipping,
  readTariff,
  shippingOf,
  type TariffDraft,
  tariffOf,
} from "./draft";

const typed = (n: string) => n.replace(".", ",");
const currencies = ["UAH", "EUR"];
const rules: Rules = {
  currencies,
  language: "uk",
  country: (c) => c,
  words: {
    required: "required",
    bad_number: "number",
    bad_percent: "percent",
    bad_range: "range",
    badCodes: (c) => `codes ${c}`,
    twice: (c) => `twice ${c}`,
    restTwice: "rest twice",
    nowhere: "nowhere",
    sameStep: "same step",
    prefix: "prefix",
    minutes: "minutes",
  },
};
const when = { from: {}, below: {}, countries: [], shippings: [], payments: [] };
const byWeight: Tariff = {
  by: "weight",
  areas: [
    {
      countries: ["UA"],
      postcodes: [],
      closed: false,
      steps: [
        { from: "0", amounts: { UAH: "70.5", EUR: "2" }, per_unit: {} },
        { from: "2", amounts: { UAH: "100" }, per_unit: { UAH: "10" } },
      ],
    },
    { countries: ["UA"], postcodes: ["95*", "01001..04999"], closed: true, steps: [] },
    { countries: [], postcodes: [], closed: false, steps: [{ from: "0", amounts: { UAH: "900" }, per_unit: {} }] },
  ],
  free_from: { UAH: "3000" },
  max_weight: "30",
};
const flat = (change: Partial<TariffDraft> = {}): TariffDraft => ({
  by: "flat",
  areas: [{ ...newArea(["UA"]), steps: [{ ...newStep("0"), amounts: { UAH: "70" } }] }],
  free_from: {},
  max_weight: "",
  ...change,
});
const wrongIn = (t: TariffDraft, kind: "branch" | "pickup" = "branch") => checkTariff(t, kind, rules);

describe("a tariff in the form", () => {
  it("comes back as it was", () => {
    const d = readTariff(byWeight, typed);
    expect(d.areas[0]?.steps[0]?.amounts).toEqual({ UAH: "70,5", EUR: "2" });
    expect(d.areas.map((a) => [a.rest, a.certain])).toEqual([
      [false, false],
      [false, true],
      [true, false],
    ]);
    expect(tariffOf(d, "branch", currencies)).toEqual(byWeight);
    // Otherwise the form would take itself for changed on every look at it.
    expect(readTariff(byWeight, typed)).toEqual(d);
  });
  it("puts steps in order and sends them as numbers", () => {
    const area = newArea(["UA"]);
    const step = (from: string, UAH: string) => ({ ...newStep(from), amounts: { UAH } });
    const t = flat({ by: "weight", areas: [{ ...area, steps: [step("0", "70"), step("10", "1 200"), step("2,5", "99,90")] }] });
    expect(tariffOf(t, "branch", currencies).areas?.[0]?.steps?.map((s) => [s.from, s.amounts?.UAH])).toEqual([
      ["0", "70"],
      ["2.5", "99.90"],
      ["10", "1200"],
    ]);
  });
  it("leaves out what does not matter any more, but does not forget it", () => {
    const d = readTariff(byWeight, typed);
    const one = tariffOf({ ...d, by: "flat" }, "branch", currencies);
    expect(one.areas?.[0]?.steps).toEqual([{ from: "0", amounts: { UAH: "70.5", EUR: "2" }, per_unit: {} }]);
    // The customer comes from anywhere, and there is only one price.
    expect(tariffOf({ ...d, by: "flat" }, "pickup", currencies).areas).toEqual([
      { countries: [], postcodes: [], closed: false, steps: [{ from: "0", amounts: { UAH: "70.5", EUR: "2" }, per_unit: {} }] },
    ]);
    // The store does not sell in euros now, and nobody would see what is wrong with them.
    expect(tariffOf(d, "branch", ["UAH"]).areas?.[0]?.steps?.[0]?.amounts).toEqual({ UAH: "70.5" });
  });
});

describe("mistakes in a tariff", () => {
  it("are found before the server finds them", () => {
    expect(wrongIn(flat())).toEqual({});
    expect(wrongIn(flat({ areas: [newArea([])] }))).toEqual({
      "areas.0.countries": "required",
      "areas.0.steps.0.amounts": "required",
    });
    expect(wrongIn(flat({ max_weight: "0", free_from: { UAH: "x" } }))).toEqual({
      "free_from.UAH": "number",
      max_weight: "number",
    });
    const closed = { ...newArea(["UA"]), closed: true };
    expect(wrongIn(flat({ areas: [closed] }))).toEqual({ areas: "nowhere" });
  });
  it("are said where they are", () => {
    const steps = ["0", "2", "2,0", ""].map((from) => ({ ...newStep(from), amounts: { UAH: "1" } }));
    expect(wrongIn(flat({ by: "weight", areas: [{ ...newArea(["UA"]), steps }] }))).toEqual({
      "areas.0.steps.2.from": "same step",
      "areas.0.steps.3.from": "number",
    });
    const [area] = flat().areas as [TariffDraft["areas"][number]];
    const codes = { ...area, certain: true, postcodes: "79*; 7 9!, 01001..99" };
    expect(wrongIn(flat({ areas: [codes] }))).toEqual({ "areas.0.postcodes": "codes 7 9!, 01001..99" });
    expect(wrongIn(flat({ areas: [area, area] }))).toEqual({ "areas.1.countries": "twice UA" });
    // The same country once more is fine if it is only for some postcodes.
    expect(wrongIn(flat({ areas: [area, { ...area, certain: true, postcodes: "79*" }] }))).toEqual({});
    const rest = { ...area, rest: true };
    expect(wrongIn(flat({ areas: [rest, rest] }))).toEqual({ "areas.1.countries": "rest twice" });
  });
  it("do not come from what is hidden", () => {
    const [area] = flat().areas as [TariffDraft["areas"][number]];
    const two = [
      { ...area, countries: [], closed: true },
      { ...area, countries: [] },
    ];
    expect(wrongIn(flat({ areas: two }), "pickup")).toEqual({});
    expect(wrongIn(flat({ areas: [{ ...area, steps: [...area.steps, newStep("")] }] }))).toEqual({});
  });
  it("postcodes are read as on the server", () => {
    for (const good of ["79000", "79*", "01001..04999", "SW1A 1AA", "00-950", "k1a*"])
      expect([good, isPostcode(good)]).toEqual([good, true]);
    for (const bad of ["", "*", "79..7999", "5..1", "79000!", "7*9"]) expect([bad, isPostcode(bad)]).toEqual([bad, false]);
  });
});

describe("a way to pay online", () => {
  const online = { ...newPayment(), kind: "module" as const, label: { uk: "Картка" } };
  const chosen = { ...online, provider: "core.trial", method: "card" };
  it("has to say who takes the money and how", () => {
    expect(checkPayment(online, rules)).toEqual({ provider: "required" });
    expect(checkPayment({ ...online, provider: "core.trial" }, rules)).toEqual({ provider: "required" });
    expect(checkPayment(chosen, rules)).toEqual({});
  });
  it("waits from half an hour to a day, an hour if nothing is said", () => {
    expect(online.hold_minutes).toBe("60");
    for (const good of ["", "30", "1440", " 90 "]) expect(checkPayment({ ...chosen, hold_minutes: good }, rules)).toEqual({});
    for (const bad of ["29", "1441", "1,5", "x"])
      expect([bad, checkPayment({ ...chosen, hold_minutes: bad }, rules)]).toEqual([bad, { hold_minutes: "minutes" }]);
    expect(paymentOf({ ...chosen, hold_minutes: "" }, currencies).hold_minutes).toBeNull();
  });
  it("sends only what belongs to its kind", () => {
    const typed = { ...chosen, instructions: { uk: "IBAN" }, hold_days: "3", hold_minutes: "45" };
    expect(paymentOf(typed, currencies)).toMatchObject({
      instructions: {},
      hold_days: null,
      hold_minutes: 45,
      provider: "core.trial",
      method: "card",
    });
    // What is hidden is not checked either.
    expect(checkPayment({ ...typed, hold_days: "x" }, rules)).toEqual({});
    expect(paymentOf({ ...typed, kind: "invoice" }, currencies)).toMatchObject({
      instructions: { uk: "IBAN" },
      hold_days: 3,
      hold_minutes: null,
      provider: null,
      method: "",
    });
  });
});

describe("the whole document", () => {
  const method: ShippingMethod = {
    id: "s1",
    kind: "branch",
    label: { uk: "Пошта" },
    note: {},
    tax_class: "c",
    enabled: true,
    tariff: byWeight,
    when,
  };
  const saved: SellingInput = {
    ask_phone: "needed",
    terms_page: null,
    order_prefix: "UA-",
    tax_abroad: "home",
    price_abroad: "price",
    shippings: [method],
    payments: [
      {
        id: "p1",
        kind: "cod",
        label: { uk: "Готівка" },
        note: {},
        instructions: {},
        when,
        hold_days: null,
        hold_minutes: null,
        provider: null,
        method: "",
        enabled: true,
      },
      {
        id: "p2",
        kind: "invoice",
        label: { uk: "Рахунок" },
        note: {},
        instructions: { uk: "IBAN" },
        when,
        hold_days: 3,
        hold_minutes: null,
        provider: null,
        method: "",
        enabled: false,
      },
      {
        id: "p4",
        kind: "module",
        label: { uk: "Картка" },
        note: {},
        instructions: {},
        when,
        hold_days: null,
        hold_minutes: 90,
        provider: "rustcart.stripe",
        method: "card",
        enabled: true,
      },
    ],
    extras: [
      {
        id: "e1",
        label: { uk: "Мале" },
        tax_class: "c",
        enabled: true,
        rule: { kind: "low_order", amounts: { UAH: "30" }, percent: "0", when: { ...when, below: { UAH: "300" } } },
      },
    ],
  };
  const draft = readSelling(saved, typed);
  it("comes back as it was", () => {
    expect(inputOf(draft, currencies)).toEqual(saved);
    const extra = { ...saved.extras[0], rule: { kind: "payment" as const, amounts: {}, percent: "2.5", when } };
    const other = { ...saved, extras: [{ ...extra, id: "e2", label: {}, tax_class: "c", enabled: true }] };
    expect(inputOf(readSelling(other, typed), currencies)).toEqual(other);
  });
  it("after a dialog a method looks as if it has been read from the server", () => {
    const d = readShipping(method, typed);
    const messy = { ...d, kind: "pickup" as const };
    const clean = readShipping(shippingOf(messy, currencies), typed);
    expect(clean.tariff.areas).toHaveLength(1);
    expect(readShipping(shippingOf(clean, currencies), typed)).toEqual(clean);
  });
  it("changes of two people come together", () => {
    const mine = { ...draft, order_prefix: "X-", payments: draft.payments.slice(0, 1) };
    const added = { ...newPayment(), id: "p3" };
    const theirs = {
      ...draft,
      ask_phone: "no",
      shippings: draft.shippings.map((s) => ({ ...s, enabled: false })),
      payments: [...draft.payments, added],
    };
    const both = mergeSelling(draft, mine, theirs);
    expect([both.ask_phone, both.order_prefix, both.shippings[0]?.enabled]).toEqual(["no", "X-", false]);
    expect(both.payments.map((p) => p.id)).toEqual(["p1", "p3"]);
    // What I have edited and somebody else has deleted stays, and keeps its name.
    const edited = { ...draft, shippings: draft.shippings.map((s) => ({ ...s, label: { uk: "Інша" } })) };
    expect(mergeSelling(draft, edited, { ...draft, shippings: [] }).shippings[0]?.id).toBe("s1");
  });
  it("a mistake of the server leads to its place", () => {
    expect(placeOf({ "shippings.0.tariff.areas.1.postcodes": "x" })).toEqual({
      list: "shippings",
      index: 0,
      inside: { "tariff.areas.1.postcodes": "x" },
    });
    expect(placeOf({ "payments.12.when.shippings": "x" })).toMatchObject({ list: "payments", index: 12 });
    expect(placeOf({ order_prefix: "x", shippings: "too many" })).toBeNull();
  });
  it("what has been deleted is not kept in conditions", () => {
    const d = { ...newExtra("c"), when: { ...when, shippings: ["s1", "gone"], payments: ["gone"] } };
    expect(onlyKnown(d, [{ id: "s1" }, { id: "s2" }], []).when).toMatchObject({ shippings: ["s1"], payments: [] });
  });
  it("new ones ask for what is missing", () => {
    expect(Object.keys(checkShipping(newShipping("UA", "c"), rules))).toEqual(["label.uk", "tariff.areas.0.steps.0.amounts"]);
    expect(Object.keys(checkShipping(newShipping(null, "c"), rules))).toContain("tariff.areas.0.countries");
    expect(checkPayment({ ...newPayment(), kind: "invoice", hold_days: "366" }, rules)).toEqual({
      "label.uk": "required",
      hold_days: "number",
    });
    expect(checkExtra({ ...newExtra("c"), label: { en: "x" } }, rules)).toEqual({ "rule.amounts": "required" });
    const range = { ...when, from: { UAH: "500" }, below: { UAH: "500" } };
    expect(checkExtra({ ...newExtra("c"), label: { en: "x" }, percent: "2", when: range }, rules)).toEqual({
      "rule.when.below.UAH": "range",
    });
  });
});
