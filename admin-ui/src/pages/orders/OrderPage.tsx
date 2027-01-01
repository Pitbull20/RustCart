import { useQuery } from "@tanstack/react-query";
import { Ban, Banknote, HandCoins, PackageCheck, Printer, Send, Undo2 } from "lucide-react";
import { useEffect, useState } from "react";
import type { OrderView } from "../../api/client.gen";
import { orderQuery } from "../../api/queries";
import { useCanIn } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Loaded, PageHeader } from "../../ui/Page";
import { Around } from "./Around";
import { GoodsBadge, MoneyBadge, StateBadge } from "./Badges";
import { CancelDialog } from "./CancelDialog";
import { CaptureDialog } from "./CaptureDialog";
import { Goods } from "./Goods";
import { History } from "./History";
import { lastList } from "./lastList";
import css from "./Order.module.css";
import { PayDialog } from "./PayDialog";
import { RefundDialog } from "./RefundDialog";
import { ShipDialog } from "./ShipDialog";
import { Slip } from "./Slip";
import { type Act, allowed, heldOf, isPickup, nextOf, receivedOf, refundableOf } from "./state";

export default function OrderPage({ params }: PageProps) {
  const order = useQuery(orderQuery(params.id ?? ""));
  return <Loaded query={order}>{(o) => <Order order={o} />}</Loaded>;
}

const DIALOGS = { ship: ShipDialog, pay: PayDialog, cancel: CancelDialog, refund: RefundDialog, capture: CaptureDialog };
/** In the order in which they happen to an order. */
const STEPS = ["ship", "pay", "capture"] as const;

function Order({ order }: { order: OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const [open, setOpen] = useState<{ act: Act; order: OrderView } | null>(null);
  const [gone, setGone] = useState(false);
  const pickup = isPickup(order);
  const server = allowed(order);
  const may = useCanIn();
  const [writes, takes] = [may(order.store, "order.write"), may(order.store, "payment.write")];
  const can = {
    ship: server.ship && writes,
    pay: server.pay && takes,
    cancel: server.cancel && writes,
    refund: server.refund && takes,
    capture: server.capture && takes,
  };
  const next = nextOf(order);
  // Giving money back is the thing to do only if the shop has money that it should not have.
  const owes = order.state === "cancelled" ? receivedOf(order) > 0 : order.payment_status === "overpaid";
  const start = (act: Act) => {
    setGone(false);
    setOpen({ act, order });
  };
  const buttons = {
    ship: (
      <Button
        key="ship"
        look={next === "ship" ? "main" : undefined}
        icon={pickup ? PackageCheck : Send}
        onClick={() => start("ship")}
      >
        {pickup ? o.hand : o.ship}
      </Button>
    ),
    pay: (
      <Button key="pay" look={next === "pay" ? "main" : undefined} icon={Banknote} onClick={() => start("pay")}>
        {o.pay}
      </Button>
    ),
    capture: (
      <Button key="capture" look={next === "capture" ? "main" : undefined} icon={HandCoins} onClick={() => start("capture")}>
        {o.capture}
      </Button>
    ),
  };
  const Dialog = open && DIALOGS[open.act];
  // biome-ignore lint/correctness/useExhaustiveDependencies: after every step
  useEffect(() => {
    // The button that had the focus is gone together with what there was to do.
    if (document.activeElement === document.body) document.querySelector<HTMLElement>("main h1")?.focus({ preventScroll: true });
  }, [order.version]);
  return (
    <>
      <div className={css.screen}>
        <PageHeader
          title={o.one(order.number)}
          back={{ to: lastList(), label: o.title }}
          intro={
            <span className="row">
              <time dateTime={order.placed_at} title={f.dateTime(order.placed_at)}>
                {f.when(order.placed_at)}
              </time>
              <StateBadge state={order.state} />
              {order.state === "open" && (
                <>
                  <MoneyBadge order={order} />
                  <GoodsBadge order={order} pickup={pickup} />
                </>
              )}
            </span>
          }
        >
          {/* What is to be done now goes first. */}
          {STEPS.toSorted((a, b) => Number(b === next) - Number(a === next)).map((act) => can[act] && buttons[act])}
          {can.refund && (
            <Button look={owes ? "main" : undefined} icon={Undo2} onClick={() => start("refund")}>
              {o.refundMoney}
            </Button>
          )}
          <Button icon={Printer} onClick={() => window.print()}>
            {o.print}
          </Button>
          {can.cancel && (
            <Button look="danger" icon={Ban} onClick={() => start("cancel")}>
              {o.cancel}
            </Button>
          )}
        </PageHeader>
        <div className={css.page}>
          <div className="stack">
            {gone && (
              <div role="alert">
                <Callout tone="warn">{o.staleGone}</Callout>
              </div>
            )}
            <Notices order={order} onRefund={can.refund ? () => start("refund") : undefined} />
            {order.comment && (
              <Callout tone="info" title={o.comment}>
                <p className={css.words}>{order.comment}</p>
              </Callout>
            )}
            <Goods order={order} />
          </div>
          <div className="stack">
            <Around order={order} />
          </div>
          <History order={order} />
        </div>
      </div>
      <Slip order={order} />
      {Dialog && (
        <Dialog
          order={open.order}
          onClose={() => setOpen(null)}
          onStale={(now) => {
            const still = allowed(now)[open.act];
            setOpen(still ? { act: open.act, order: now } : null);
            setGone(!still);
          }}
        />
      )}
    </>
  );
}

/** What has to be known about the money before anything else is done with the order. */
function Notices({ order, onRefund }: { order: OrderView; onRefund?: () => void }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const money = (n: number) => f.minor(n, order.currency);
  const cancelled = order.state === "cancelled";
  const received = receivedOf(order);
  const held = heldOf(order);
  // A refund that is on its way is not asked for again.
  const left = order.payments.reduce((n, p) => n + refundableOf(p), 0);
  const over = received - order.total_minor;
  const extra = cancelled ? received : order.payment_status === "overpaid" ? over : 0;
  return (
    <>
      {order.awaits_money && order.state === "open" && (
        <Callout tone="info">{o.awaiting(order.payment_due_at ? f.when(order.payment_due_at) : null)}</Callout>
      )}
      {extra > 0 &&
        (left > 0 ? (
          <Callout tone="warn">
            <p>{cancelled ? o.leftCancelled(money(extra)) : o.leftOver(money(extra))}</p>
            {onRefund && (
              <div>
                <Button icon={Undo2} onClick={onRefund}>
                  {o.refundMoney}
                </Button>
              </div>
            )}
          </Callout>
        ) : (
          <Callout tone="info">{o.refundComing}</Callout>
        ))}
      {cancelled && held > 0 && <Callout tone="info">{o.releasing(money(held))}</Callout>}
    </>
  );
}
