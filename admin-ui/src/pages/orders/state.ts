import type { OrderLine, OrderView } from "../../api/client.gen";
import { isZero, subtract } from "../../lib/decimal";

/** Money that is given to the courier, so there is nothing to wait for before sending. */
export const COD = "core.cod";
const OWING = ["unpaid", "partially_paid"];
/** A parcel that is not on its way any more, and its goods are here again. */
const BACK = ["cancelled", "failed", "returned"];

/** How many pieces have not been sent yet. What is not a thing is never sent. */
export const leftOf = (l: Pick<OrderLine, "kind" | "qty" | "shipped">): string =>
  l.kind === "physical" ? subtract(l.qty, l.shipped) : "0";

export const isPickup = (o: Pick<OrderView, "address">) => o.address.kind === "pickup";

/** What has come and has not been given back. */
export const receivedOf = (o: Pick<OrderView, "payments">): number =>
  o.payments.reduce((n, p) => n + p.captured_minor - p.refunded_minor, 0);
/** What the server would take as a payment now. */
export const owedOf = (o: Pick<OrderView, "payments">): number => {
  const [first] = o.payments;
  return first ? Math.max(0, first.amount_minor - first.captured_minor) : 0;
};

export type Act = "ship" | "pay" | "cancel";
type Facts = Pick<OrderView, "state" | "payment_status" | "payments" | "shipments"> & {
  lines: Pick<OrderLine, "kind" | "qty" | "shipped">[];
};
/** What the server would agree to, by the same rules. */
export function allowed(o: Facts): Record<Act, boolean> {
  const alive = o.state !== "cancelled";
  return {
    ship: alive && o.lines.some((l) => !isZero(leftOf(l))),
    pay: alive && owedOf(o) > 0,
    cancel: alive && o.shipments.every((s) => BACK.includes(s.state)),
  };
}
/** What is to be done now: goods that are paid in advance wait for the money, the others go at once. */
export function nextOf(o: Facts): "ship" | "pay" | null {
  const can = allowed(o);
  const settled = !OWING.includes(o.payment_status) || o.payments.some((p) => p.module === COD);
  if (can.ship && settled) return "ship";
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
