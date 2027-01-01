import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Badge, type Tone } from "../../ui/Bits";

interface Order {
  state: string;
  payment_status: string;
  fulfillment_status: string;
  awaits_money?: boolean;
}
const MONEY: Record<string, Tone> = {
  unpaid: "warn",
  pending: "info",
  authorized: "info",
  partially_paid: "warn",
  paid: "good",
  overpaid: "bad",
};
const GOODS: Record<string, Tone> = { unfulfilled: "info", partial: "info", fulfilled: "good" };

/** What is over and owes nothing to anybody. */
const SETTLED = ["unpaid", "refunded"];

export function MoneyBadge({ order: o }: { order: Order }) {
  const { t } = useI18n();
  // Nobody owes anything yet: the customer is on the page of the bank, and most of them never come back.
  if (o.awaits_money && o.state === "open") return <Badge tone="neutral">{t.orders.paying}</Badge>;
  // Colours are for what still has to be done: money for a cancelled order has to be given back.
  const tone = o.state !== "cancelled" ? MONEY[o.payment_status] : SETTLED.includes(o.payment_status) ? undefined : "warn";
  return <Badge tone={tone ?? "neutral"}>{named(t.orders.money, o.payment_status)}</Badge>;
}
export function GoodsBadge({ order: o, pickup }: { order: Order; pickup?: boolean }) {
  const { t } = useI18n();
  const texts = pickup ? t.orders.pickups : t.orders.goods;
  const tone = o.state === "cancelled" ? undefined : GOODS[o.fulfillment_status];
  return <Badge tone={tone ?? "neutral"}>{named(texts, o.fulfillment_status)}</Badge>;
}
/** Only for those that are over: an open one is described by its money and its goods. */
export function StateBadge({ state }: { state: string }) {
  const { t } = useI18n();
  if (state === "open") return null;
  return <Badge tone={state === "completed" ? "good" : "neutral"}>{named(t.orders.states, state)}</Badge>;
}
