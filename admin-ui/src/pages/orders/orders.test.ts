import { describe, expect, it } from "vitest";
import type { OrderLine, OrderOperation, OrderPayment, OrderShipment } from "../../api/client.gen";
import { isWaiting } from "../../api/queries";
import { ANY, addressOf, conditions, readFilter } from "./filter";
import {
  addressLines,
  allowed,
  capturableOf,
  heldOf,
  leftOf,
  nextOf,
  owedOf,
  paymentState,
  receivedOf,
  refundableOf,
  sumsOf,
} from "./state";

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
const paid = (module: string, captured: number, refunded = 0, change: Partial<OrderPayment> = {}): OrderPayment => ({
  id: "x",
  module,
  name: "",
  state: "",
  amount_minor: 10000,
  authorized_minor: 0,
  captured_minor: captured,
  refunded_minor: refunded,
  charged_back_minor: 0,
  test: false,
  operations: refunded ? [did("refund", "succeeded", refunded)] : [],
  ...change,
});
const did = (kind: string, state: string, amount_minor: number): OrderOperation => ({
  id: `${kind}-${state}`,
  kind,
  state,
  amount_minor,
  reason: "",
  can_settle: state === "pending",
  at: "2027-01-01T00:00:00Z",
});
const held = (change: Partial<OrderPayment> = {}) => paid("rustcart.stripe", 0, 0, { authorized_minor: 10000, ...change });
const parcel = (state: string): OrderShipment => ({ id: "s", state, carrier: "", tracking_no: "", tracking_url: "", lines: [] });
const order = (change: object = {}) => ({
  state: "open",
  payment_status: "unpaid",
  awaits_money: false,
  total_minor: 10000,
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
  it("does not hurry while the customer or the bank is busy with the money", () => {
    expect(nextOf(order({ awaits_money: true, payments: [paid("rustcart.stripe", 0)] }))).toBeNull();
    expect(nextOf(order({ payment_status: "pending", payments: [paid("rustcart.stripe", 0)] }))).toBeNull();
  });
  it("takes held money once the goods have gone", () => {
    const o = { payment_status: "authorized", payments: [held()] };
    expect(nextOf(order(o))).toBe("ship");
    expect(nextOf(order({ ...o, lines: [line("2", "2")], shipments: [parcel("in_transit")] }))).toBe("capture");
    // There is nothing to send, so the money is all that is left to do.
    expect(nextOf(order({ ...o, lines: [line("1", "0", "digital")] }))).toBe("capture");
  });
  it("offers only what the server would agree to", () => {
    const none = { refund: false, capture: false };
    expect(allowed(order())).toEqual({ ship: true, pay: true, cancel: true, ...none });
    expect(allowed(order({ state: "cancelled" }))).toEqual({ ship: false, pay: false, cancel: false, ...none });
    expect(allowed(order({ shipments: [parcel("in_transit")] })).cancel).toBe(false);
    expect(allowed(order({ shipments: [parcel("returned")] })).cancel).toBe(true);
    // A file is not put in a box.
    expect(allowed(order({ lines: [line("1", "0", "digital")] })).ship).toBe(false);
    // By the whole order, however it was meant to be paid; and an order for nothing takes nothing.
    expect(allowed(order({ payments: [] })).pay).toBe(true);
    expect(allowed(order({ total_minor: 0, payments: [] })).pay).toBe(false);
    expect(leftOf(line("1.5", "0.5"))).toBe("1");
  });
  it("gives money back for a cancelled order too", () => {
    const o = { state: "cancelled", payment_status: "paid", payments: [paid("rustcart.stripe", 10000)] };
    expect(allowed(order(o))).toMatchObject({ refund: true, capture: false, pay: false });
    const asked = paid("rustcart.stripe", 10000, 0, { operations: [did("refund", "pending", 10000)] });
    expect(allowed(order({ ...o, payments: [asked] })).refund).toBe(false);
  });
  it("takes only money that is held and is not being taken", () => {
    expect(allowed(order({ payments: [held()] })).capture).toBe(true);
    expect(allowed(order({ state: "cancelled", payments: [held()] })).capture).toBe(false);
    const taking = held({ operations: [did("capture", "pending", 10000)] });
    expect(allowed(order({ payments: [taking] })).capture).toBe(false);
    // A failed attempt does not stand in the way.
    expect(allowed(order({ payments: [held({ operations: [did("capture", "failed", 10000)] })] })).capture).toBe(true);
    const second = held({ id: "y", authorized_minor: 500 });
    // One at a time, and nothing when it has been paid in another way.
    const of = (...payments: OrderPayment[]) => capturableOf({ total_minor: 10000, payments })?.id;
    expect([of(taking, second), of(second), of(second, paid("core.cod", 10000))]).toEqual([undefined, "y", undefined]);
    expect(heldOf({ payments: [held(), second, paid("rustcart.stripe", 100, 0, { authorized_minor: 100 })] })).toBe(10500);
  });
  it("knows how much has come and how much is to come", () => {
    const o = { total_minor: 10000, payments: [paid("core.invoice", 4000, 1000)] };
    expect([receivedOf(o), owedOf(o)]).toEqual([3000, 6000]);
    const two = [paid("rustcart.stripe", 10000, 0, { charged_back_minor: 10000 }), paid("core.invoice", 2000)];
    expect([receivedOf({ payments: two }), owedOf({ total_minor: 10000, payments: two })]).toEqual([2000, 8000]);
    expect(owedOf({ total_minor: 10000, payments: [paid("core.cod", 12000)] })).toBe(0);
  });
  it("does not give back twice what has been asked for", () => {
    const operations = [did("refund", "succeeded", 1000), did("refund", "pending", 2000), did("refund", "failed", 4000)];
    expect(refundableOf(paid("rustcart.stripe", 10000, 1000, { operations }))).toBe(7000);
    expect(refundableOf(paid("rustcart.stripe", 10000, 0, { charged_back_minor: 10000 }))).toBe(0);
    expect(refundableOf(held())).toBe(0);
  });
  it("says of cash that it has not come, not that somebody is working on it", () => {
    expect(paymentState({ module: "core.cod", state: "pending", captured_minor: 0 })).toBe("awaited");
    expect(paymentState({ module: "core.invoice", state: "pending", captured_minor: 500 })).toBe("partly");
    expect(paymentState({ module: "core.invoice", state: "captured", captured_minor: 500 })).toBe("captured");
    expect(paymentState({ module: "rustcart.stripe", state: "pending", captured_minor: 0 })).toBe("pending");
  });
  it("is read again while an answer is on its way", () => {
    const quiet = { state: "open", awaits_money: false, payments: [paid("rustcart.stripe", 100)] };
    expect(isWaiting(quiet)).toBe(false);
    expect(isWaiting({ ...quiet, awaits_money: true })).toBe(true);
    // The customer has gone back to the cart, and nobody is coming to pay this one.
    expect(isWaiting({ ...quiet, awaits_money: true, state: "cancelled" })).toBe(false);
    const asked = paid("rustcart.stripe", 100, 0, { operations: [did("refund", "pending", 100)] });
    expect(isWaiting({ ...quiet, payments: [asked] })).toBe(true);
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
