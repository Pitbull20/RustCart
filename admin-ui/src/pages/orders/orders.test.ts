import { describe, expect, it } from "vitest";
import type { OrderLine, OrderPayment, OrderShipment } from "../../api/client.gen";
import { ANY, addressOf, conditions, readFilter } from "./filter";
import { addressLines, allowed, leftOf, nextOf, owedOf, receivedOf, sumsOf } from "./state";

const line = (qty: string, shipped = "0", kind = "physical"): OrderLine => ({
  id: "l",
  product: "p",
  variant: "v",
  sku: "s",
  name: "n",
  options: [],
  unit_price: "120",
  kind,
  qty,
  shipped,
  discount_minor: 2000,
  net_minor: 8333,
  tax_minor: 1667,
  gross_minor: 10000,
});
const paid = (module: string, captured: number, refunded = 0): OrderPayment => ({
  id: "x",
  module,
  name: "",
  state: "",
  amount_minor: 10000,
  captured_minor: captured,
  refunded_minor: refunded,
});
const parcel = (state: string): OrderShipment => ({ id: "s", state, carrier: "", tracking_no: "", tracking_url: "", lines: [] });
const order = (change: object = {}) => ({
  state: "open",
  payment_status: "unpaid",
  lines: [line("2")],
  payments: [paid("core.invoice", 0)],
  shipments: [] as OrderShipment[],
  ...change,
});

describe("what to do with an order", () => {
  it("waits for money only if it comes before the goods", () => {
    expect(nextOf(order())).toBe("pay");
    expect(nextOf(order({ payments: [paid("core.cod", 0)] }))).toBe("ship");
    expect(nextOf(order({ payment_status: "partially_paid", payments: [paid("core.invoice", 500)] }))).toBe("pay");
    expect(nextOf(order({ payment_status: "paid", payments: [paid("core.invoice", 10000)] }))).toBe("ship");
  });
  it("asks for the money of what has been brought", () => {
    const sent = { lines: [line("2", "2")], shipments: [parcel("in_transit")], payments: [paid("core.cod", 0)] };
    expect(nextOf(order(sent))).toBe("pay");
    expect(nextOf(order({ ...sent, lines: [line("2", "1")] }))).toBe("ship");
    expect(
      nextOf(order({ ...sent, state: "completed", payment_status: "paid", payments: [paid("core.cod", 10000)] })),
    ).toBeNull();
  });
  it("offers only what the server would agree to", () => {
    expect(allowed(order())).toEqual({ ship: true, pay: true, cancel: true });
    expect(allowed(order({ state: "cancelled" }))).toEqual({ ship: false, pay: false, cancel: false });
    expect(allowed(order({ shipments: [parcel("in_transit")] })).cancel).toBe(false);
    expect(allowed(order({ shipments: [parcel("returned")] })).cancel).toBe(true);
    // A file is not put in a box.
    expect(allowed(order({ lines: [line("1", "0", "digital")] })).ship).toBe(false);
    expect(allowed(order({ payments: [] })).pay).toBe(false);
    expect(leftOf(line("1.5", "0.5"))).toBe("1");
  });
  it("knows how much has come and how much is to come", () => {
    const o = { payments: [paid("core.invoice", 4000, 1000)] };
    expect([receivedOf(o), owedOf(o)]).toEqual([3000, 6000]);
  });
});

describe("sums as the customer has seen them", () => {
  const charge = { kind: "shipping", name: "Courier", discount_minor: 1200, net_minor: 0, tax_minor: 0, gross_minor: 0 };
  it("with the tax inside", () => {
    expect(sumsOf({ lines: [line("1")], charges: [charge], prices_include_tax: true, tax_minor: 1667 })).toEqual({
      goods: 12000,
      charges: [{ name: "Courier", kind: "shipping", amount: 1200 }],
      inside: true,
    });
  });
  it("without it, or where there is none", () => {
    expect(sumsOf({ lines: [line("1")], charges: [], prices_include_tax: false, tax_minor: 1667 })).toMatchObject({
      goods: 10333,
      inside: false,
    });
    expect(sumsOf({ lines: [], charges: [], prices_include_tax: true, tax_minor: 0 }).inside).toBeNull();
  });
});

it("an address is written as on a parcel", () => {
  const a = { kind: "branch", name: "Олена", country: "UA", city: "Львів", postcode: "79000", line1: "Відділення 12", line2: "" };
  expect(addressLines(a, () => "Україна")).toEqual(["Олена", "Відділення 12", "79000, Львів", "Україна"]);
  expect(addressLines({ kind: "pickup", name: "Олена", company: "ТОВ", tax_number: "123" }, String)).toEqual([
    "Олена",
    "ТОВ, 123",
  ]);
});

describe("the address of the list", () => {
  it("says only what is not usual", () => {
    expect(addressOf(ANY)).toBe("/orders");
    const f = { q: "a+b@c.d", only: "to_ship", store: "s", page: 3 } as const;
    expect(addressOf(f)).toBe("/orders?only=to_ship&q=a%2Bb%40c.d&store=s&page=3");
    expect(readFilter(new URLSearchParams(addressOf(f).split("?")[1]))).toEqual(f);
  });
  it("is read however it has been typed", () => {
    expect(readFilter(new URLSearchParams("only=open&page=-2"))).toEqual(ANY);
    expect(conditions(ANY)).toEqual({ q: undefined, only: "all", store: undefined, page: 1, limit: 50 });
  });
});
