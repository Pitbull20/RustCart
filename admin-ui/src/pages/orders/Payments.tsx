import { useQueryClient } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import * as api from "../../api/client.gen";
import { isCode } from "../../api/http";
import { useCanIn } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { Badge, CopyButton, Facts, type Tone } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { ask } from "../../ui/Dialog";
import { Card } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { MoneyBadge } from "./Badges";
import css from "./Order.module.css";
import { heldOf, isByHand, owedOf, paymentState, receivedOf } from "./state";

const PAYMENT_TONES: Record<string, Tone> = {
  awaited: "warn",
  partly: "warn",
  action_required: "info",
  pending: "info",
  authorized: "info",
  captured: "good",
  failed: "bad",
};
const OPERATION_TONES: Record<string, Tone> = { pending: "info", succeeded: "good", failed: "bad" };
/** What the shop asks for, and somebody may have to say how it has ended. */
/** Nobody has ever gone to pay with such a one. */
const NEVER = ["created"];

/** How much has come, and what has happened to it at whoever takes it. */
export function Payments({ order }: { order: api.OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const takes = useCanIn()(order.store, "payment.write");
  const money = (n: number) => f.minor(n, order.currency);
  const kept = receivedOf(order);
  const held = heldOf(order);
  const back = order.payments.reduce((n, p) => n + p.refunded_minor, 0);
  const lost = order.payments.reduce((n, p) => n + p.charged_back_minor, 0);
  const received = kept + back + lost;
  const owed = order.state === "cancelled" ? 0 : owedOf(order);
  const over = kept - order.total_minor;
  // Even what was paid long ago: a bank may have taken it back since then.
  const askable = order.payments.some((p) => !isByHand(p.module) && !NEVER.includes(p.state));
  const check = useAction(() => api.checkPayment({ id: order.id }), o.checked);
  return (
    <Card title={o.payment} actions={<MoneyBadge order={order} />}>
      <div className="stack">
        <ul className={css.payments}>
          {order.payments.map((p) => (
            <Payment key={p.id} order={order} payment={p} takes={takes} />
          ))}
        </ul>
        {takes && askable && (
          <div>
            <Button icon={RefreshCw} busy={check.busy} onClick={() => check.start()}>
              {o.check}
            </Button>
          </div>
        )}
        <Facts
          rows={[
            [o.grand, money(order.total_minor)],
            [o.held, held > 0 && money(held)],
            [o.received, received > 0 && money(received)],
            [o.refunded, back > 0 && money(back)],
            [o.takenBack, lost > 0 && money(lost)],
            [o.kept, back + lost > 0 && <span className="strong">{money(kept)}</span>],
            [o.left, owed > 0 && received > 0 && <span className="strong">{money(owed)}</span>],
            [o.over, over > 0 && order.payment_status === "overpaid" && <span className="strong">{money(over)}</span>],
          ]}
        />
        {/* For a customer who is on the page of the bank the top of the order says it. */}
        {order.payment_due_at && owed > 0 && !order.awaits_money && (
          <p className="small soft">{o.dueAt(f.when(order.payment_due_at))}</p>
        )}
      </div>
    </Card>
  );
}

interface Of {
  order: api.OrderView;
  takes: boolean;
}
function Payment({ order, payment: p, takes }: Of & { payment: api.OrderPayment }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const state = paymentState(p);
  return (
    <li>
      <div className="row">
        <span className="strong">{p.name || o.byHandName}</span>
        <Badge tone={PAYMENT_TONES[state] ?? "neutral"}>{named(o.paymentStates, state)}</Badge>
        {p.test && <Badge tone="warn">{o.testPayment}</Badge>}
      </div>
      {/* With one payment it is the sum of the order. */}
      {order.payments.length > 1 && <p className="small soft">{f.minor(p.amount_minor, order.currency)}</p>}
      {p.reference && (
        <div className={css.reference}>
          <span className="small soft">{o.reference}</span>
          <code>{p.reference}</code>
          <CopyButton text={p.reference} label={o.copyReference} />
        </div>
      )}
      {p.operations.length > 0 && (
        <ol className={css.operations} aria-label={o.journal}>
          {p.operations.map((x) => (
            <Operation key={x.id} order={order} operation={x} takes={takes} />
          ))}
        </ol>
      )}
    </li>
  );
}

function Operation({ order, operation: x, takes }: Of & { operation: api.OrderOperation }) {
  const { t, f } = useI18n();
  const o = t.orders;
  return (
    <li>
      <div className={css.operation}>
        <span>{named(o.operations, x.kind)}</span>
        <span className="strong nums">{f.minor(x.amount_minor, order.currency)}</span>
      </div>
      <div className="row small">
        <Badge tone={OPERATION_TONES[x.state] ?? "neutral"}>{named(o.operationStates, x.state)}</Badge>
        <time className="soft" dateTime={x.at} title={f.dateTime(x.at)}>
          {f.when(x.at)}
        </time>
      </div>
      {x.error && <p className={`small ${css.wrong}`}>{o.errorSaid(x.error)}</p>}
      {x.reason && <p className="small">{o.reasonSaid(x.reason)}</p>}
      {x.can_settle && <Unconfirmed order={order} operation={x} takes={takes} />}
    </li>
  );
}

/** A refund, or taking the money, that the payment system has not said anything about. Whoever has looked there may say how it has ended. */
function Unconfirmed({ order, operation, takes }: Of & { operation: api.OrderOperation }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const queries = useQueryClient();
  const sum = f.minor(operation.amount_minor, order.currency);
  const settle = useAction(async (done: boolean) => {
    try {
      await api.settleOperation({ id: order.id, body: { transaction: operation.id, done } });
    } catch (e) {
      // The payment system has answered while the question was on the screen.
      if (isCode(e, "settled")) await queries.invalidateQueries();
      throw e;
    }
    toast({ kind: "ok", text: done ? o.settledYes : o.settledNo });
  });
  const back = operation.kind === "refund";
  const [yes, no] = back ? [o.settleYes, o.settleNo] : [o.takenYes, o.takenNo];
  const decide = async (done: boolean) => {
    const answer = done ? yes : no;
    const text = back ? (done ? o.settleYesText(sum) : o.settleNoText(sum)) : done ? o.takenYesText(sum) : o.takenNoText(sum);
    if (await ask({ title: answer, text, action: answer, danger: true })) settle.start(done);
  };
  return (
    <div className="stack-s">
      <p className="small">{o.unconfirmed}</p>
      {takes && (
        <div className="row">
          <Button busy={settle.busy} onClick={() => void decide(true)}>
            {yes}
          </Button>
          <Button busy={settle.busy} onClick={() => void decide(false)}>
            {no}
          </Button>
        </div>
      )}
    </div>
  );
}
