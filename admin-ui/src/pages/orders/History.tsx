import {
  Ban,
  Banknote,
  CircleQuestionMark,
  CircleX,
  Hourglass,
  LockKeyhole,
  LockOpen,
  Mail,
  MailX,
  NotebookPen,
  Package,
  RotateCcw,
  Send,
  ShieldCheck,
  ShoppingBag,
  TriangleAlert,
  Undo2,
} from "lucide-react";
import type { ReactNode } from "react";
import * as api from "../../api/client.gen";
import { useCanIn } from "../../app/access";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { useForm } from "../../lib/form";
import { Link } from "../../lib/router";
import { AreaField, CheckField } from "../../ui/Field";
import { Card, Form } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { LetterHint } from "./Notify";
import css from "./Order.module.css";
import { isPickup } from "./state";

const ICONS: Record<string, typeof Mail> = {
  placed: ShoppingBag,
  paid: Banknote,
  authorized: LockKeyhole,
  processing: Hourglass,
  payment_failed: CircleX,
  refund_asked: Undo2,
  refunded: Undo2,
  refund_failed: TriangleAlert,
  refund_unclear: CircleQuestionMark,
  capture_failed: TriangleAlert,
  capture_unclear: CircleQuestionMark,
  hold_lost: TriangleAlert,
  overpaid: TriangleAlert,
  payment_unclear: CircleQuestionMark,
  chargeback: TriangleAlert,
  chargeback_won: ShieldCheck,
  let_go: LockOpen,
  money_left: TriangleAlert,
  revived: RotateCcw,
  shipped: Package,
  cancelled: Ban,
  note: NotebookPen,
  letter: Mail,
  no_letter: MailX,
  letter_refused: MailX,
};

export function History({ order }: { order: api.OrderView }) {
  const { t } = useI18n();
  const editable = useCanIn()(order.store, "order.write");
  return (
    <Card title={t.orders.history}>
      <div className="stack">
        {editable && <Note order={order} />}
        <ol className={css.events}>
          {order.events.map((e) => (
            <Event key={e.id} order={order} event={e} />
          ))}
        </ol>
      </div>
    </Card>
  );
}

const EMPTY = { text: "", to_customer: false };
function Note({ order }: { order: api.OrderView }) {
  const { t } = useI18n();
  const o = t.orders;
  const form = useForm({
    initial: EMPTY,
    required: ["text"],
    submit: (body) => api.addOrderNote({ id: order.id, body }).then(() => body),
    done({ text, to_customer }, now) {
      toast({ kind: "ok", text: to_customer ? o.noteSent : o.noteSaved });
      // On a slow connection a person begins the next one before this one has gone.
      form.restart(EMPTY, now.text === text ? {} : now);
    },
  });
  const aloud = form.values.to_customer;
  return (
    <div className={css.note} data-aloud={aloud || undefined}>
      {/* The button says who is going to read it: a word between colleagues must not go to the customer by mistake. */}
      <Form form={form} action={aloud ? o.sendNote : o.saveNote} always>
        <AreaField label={o.addNote} wide maxLength={2000} {...form.field("text")} />
        <CheckField
          label={o.toCustomer}
          hint={aloud ? <LetterHint order={order} /> : o.toCustomerHint}
          {...form.field("to_customer")}
        />
      </Form>
    </div>
  );
}

function Event({ order, event: e }: { order: api.OrderView; event: api.OrderEvent }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const mine = e.kind === "note" && !e.customer_visible;
  const Icon = e.kind === "note" && e.customer_visible ? Send : (ICONS[e.kind] ?? NotebookPen);
  // Letters go by themselves, whoever has pressed the button.
  const who = e.kind.includes("letter") ? "" : (e.staff ?? named(o.actors, e.actor));
  return (
    <li data-mine={mine || undefined}>
      <span className={css.mark}>
        <Icon size={16} aria-hidden="true" />
      </span>
      <div>
        <div className={css.happened}>
          <Said order={order} event={e} />
          <span className="small soft">
            {who && <>{who} · </>}
            <time dateTime={e.at} title={f.dateTime(e.at)}>
              {f.when(e.at)}
            </time>
          </span>
        </div>
        {e.message && <p className={css.words}>{e.message}</p>}
      </div>
    </li>
  );
}

function Said({ order, event: e }: { order: api.OrderView; event: api.OrderEvent }): ReactNode {
  const { t, f } = useI18n();
  const o = t.orders;
  const can = useCanIn();
  const text = (key: string) => (typeof e.data[key] === "string" ? (e.data[key] as string) : "");
  const title = <span className="strong">{named(o.events, e.kind)}</span>;
  switch (e.kind) {
    case "shipped": {
      const s = order.shipments.find((x) => x.id === e.data.shipment);
      const how = s ? [s.carrier, s.tracking_no].filter(Boolean).join(", ") : "";
      return (
        <span>
          <span className="strong">{isPickup(order) ? o.handedEvent : o.events.shipped}</span>
          {how && <>: {how}</>}
        </span>
      );
    }
    case "cancelled": {
      const why = e.data.late === true ? o.lateEvent : e.data.changed === true ? o.changedEvent : o.events.cancelled;
      return <span className="strong">{why}</span>;
    }
    case "note":
      return <span className="strong">{e.customer_visible ? o.messageEvent : o.events.note}</span>;
    case "letter":
      return (
        <span>
          {title} {o.eventLetter(named(o.lettersAbout, text("letter")), text("to"))}
        </span>
      );
    case "letter_refused":
      return (
        <span>
          {title} {o.eventLetter(named(o.lettersAbout, text("letter")), text("to"))}
        </span>
      );
    case "no_letter": {
      // There is one after every step, and one link is enough for all of them.
      const latest = order.events.find((x) => x.kind === "no_letter")?.id === e.id;
      return (
        <span className="soft">
          {o.events.no_letter}
          {latest && can(order.store, "setting.read") && (
            <>
              . <Link to={`/mail?store=${order.store}`}>{o.setUpMail}</Link>
            </>
          )}
        </span>
      );
    }
    default: {
      // Whatever has happened to money says how much.
      const sum = e.data.amount_minor;
      if (typeof sum !== "number" || sum <= 0) return title;
      return (
        <span>
          {title}: {f.minor(sum, order.currency)}
        </span>
      );
    }
  }
}
