import type { OrderLine, OrderPayment, OrderView } from "../../api/client.gen";
import { isZero, subtract } from "../../lib/decimal";

/** Money that is given to the courier, so there is nothing to wait for before sending. */
export const COD = "core.cod";
/** Cash and bank accounts: there is nobody to ask, so a person gives such money back and says so. */
export const isByHand = (module: string) => module === COD || module === "core.invoice";
const OWING = ["unpaid", "pending", "partially_paid"];
/** A parcel that is not on its way any more, and its goods are here again. */
const BACK = ["cancelled", "failed", "returned"];

/** How many pieces have not been sent yet. What is not a thing is never sent. */
export const leftOf = (l: Pick<OrderLine, "kind" | "qty" | "shipped">): string =>
  l.kind === "physical" ? subtract(l.qty, l.shipped) : "0";

export const isPickup = (o: Pick<OrderView, "address">) => o.address.kind === "pickup";

/** What has come and has not gone back: neither by a refund nor taken by the bank. */
export const receivedOf = (o: Pick<OrderView, "payments">): number =>
  o.payments.reduce((n, p) => n + p.captured_minor - p.refunded_minor - p.charged_back_minor, 0);
/** How much of the order a payment has paid, as the server counts it: a part that has gone back is a discount, all of it is nothing paid. */
const countsOf = (p: Pick<OrderPayment, "captured_minor" | "refunded_minor" | "charged_back_minor">): number => {
  const got = p.captured_minor - p.charged_back_minor;
  return p.refunded_minor >= got ? 0 : got;
};
/** What the server would take as a payment now: by the whole order, however it was meant to be paid. */
export const owedOf = (o: Pick<OrderView, "total_minor" | "payments">): number =>
  Math.max(0, o.total_minor - o.payments.reduce((n, p) => n + countsOf(p), 0));

/** What can still be given back. A refund that nobody has confirmed yet is not asked for twice. */
export function refundableOf(p: Pick<OrderPayment, "captured_minor" | "charged_back_minor" | "operations">): number {
  const asked = p.operations.filter((x) => x.kind === "refund" && x.state !== "failed").reduce((n, x) => n + x.amount_minor, 0);
  return Math.max(0, p.captured_minor - p.charged_back_minor - asked);
}
/** Held on cards and not taken yet. */
export const heldOf = (o: Pick<OrderView, "payments">): number =>
  o.payments.reduce((n, p) => n + (p.captured_minor === 0 ? p.authorized_minor : 0), 0);
/** The payment that the server would take money from: the first that holds some, if anything is left to pay and nothing is being taken already. */
export function capturableOf(o: Pick<OrderView, "total_minor" | "payments">): OrderPayment | undefined {
  const taking = o.payments.some((p) => p.operations.some((x) => x.kind === "capture" && x.state === "pending"));
  if (taking || owedOf(o) === 0) return undefined;
  return o.payments.find((p) => p.captured_minor === 0 && p.authorized_minor > 0);
}
/** The state of a payment as people are told it: cash and bank accounts are not "being processed" by anybody. */
export function paymentState(p: Pick<OrderPayment, "module" | "state" | "captured_minor">): string {
  if (!isByHand(p.module) || (p.state !== "created" && p.state !== "pending")) return p.state;
  return p.captured_minor > 0 ? "partly" : "awaited";
}

export type Act = "ship" | "pay" | "cancel" | "refund" | "capture";
type Facts = Pick<OrderView, "state" | "payment_status" | "awaits_money" | "total_minor" | "payments" | "shipments"> & {
  lines: Pick<OrderLine, "kind" | "qty" | "shipped">[];
};
/** What the server would agree to, by the same rules. */
export function allowed(o: Facts): Record<Act, boolean> {
  const alive = o.state !== "cancelled";
  return {
    ship: alive && o.lines.some((l) => !isZero(leftOf(l))),
    pay: alive && owedOf(o) > 0,
    cancel: alive && o.shipments.every((s) => BACK.includes(s.state)),
    // A cancelled order too: that is when it is needed most.
    refund: o.payments.some((p) => refundableOf(p) > 0),
    capture: alive && capturableOf(o) !== undefined,
  };
}
/** What is to be done now: goods that are paid in advance wait for the money, the others go at once. */
export function nextOf(o: Facts): "ship" | "pay" | "capture" | null {
  // Nothing is to be done while the customer or the bank is busy with the money: most who leave to pay never come back.
  if (o.awaits_money || o.payment_status === "pending") return null;
  const can = allowed(o);
  const settled = !OWING.includes(o.payment_status) || o.payments.some((p) => p.module === COD);
  if (can.ship && settled) return "ship";
  // Everything has gone, and the money is still only held: a bank lets it go after a while.
  if (can.capture) return "capture";
  if (can.pay) return "pay";
  return can.ship ? "ship" : null;
}

export interface Sums {
  goods: number;
  /** Delivery and the rest, before promotions that have paid for them. */
  charges: { name: string; kind: string; amount: number }[];
  /** Whether what is above already has the tax inside. `null` if there is no tax at all. */
  inside: boolean | null;
}
/** As the customer has seen it: either everything has the tax inside, or nothing has. */
export function sumsOf(o: Pick<OrderView, "lines" | "charges" | "prices_include_tax" | "tax_minor">): Sums {
  const full = (x: { net_minor: number; gross_minor: number; discount_minor: number }) =>
    (o.prices_include_tax ? x.gross_minor : x.net_minor) + x.discount_minor;
  return {
    goods: o.lines.reduce((n, l) => n + full(l), 0),
    charges: o.charges.map((c) => ({ name: c.name, kind: c.kind, amount: full(c) })),
    inside: o.tax_minor === 0 ? null : o.prices_include_tax,
  };
}
export const fullOf = (o: Pick<OrderView, "prices_include_tax">, l: OrderLine): number =>
  (o.prices_include_tax ? l.gross_minor : l.net_minor) + l.discount_minor;

/** Lines of an address the way they are written on a parcel. */
export function addressLines(a: OrderView["address"], country: (code: string) => string): string[] {
  const join = (...parts: (string | undefined)[]) => parts.filter(Boolean).join(", ");
  return [a.name ?? "", join(a.company, a.tax_number), join(a.line1, a.line2), join(a.postcode, a.city, a.region)]
    .concat(a.country ? country(a.country) : "")
    .filter(Boolean);
}
