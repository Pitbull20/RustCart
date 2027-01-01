import { useRef } from "react";
import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { compare, isZero, places, plain } from "../../lib/decimal";
import type { FieldErrors } from "../../lib/form";
import { digitsOf, fromMinor } from "../../lib/money";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Dialog } from "../../ui/Dialog";
import { AreaField, SelectField, TextField } from "../../ui/Field";
import { Form } from "../../ui/Page";
import { Notify } from "./Notify";
import { isByHand, refundableOf } from "./state";
import { type ActProps, useOrderForm } from "./useOrderForm";

/** Money goes back: the way it has come, or by hand if nobody can be asked. */
export function RefundDialog({ order, ...rest }: ActProps) {
  const { t, f } = useI18n();
  const o = t.orders;
  const { currency } = order;
  const money = (n: number) => f.minor(n, currency);
  const typed = (n: number) => f.typed(fromMinor(n, currency));
  const payments = order.payments.filter((p) => refundableOf(p) > 0);
  // The server takes the latest if it is not told which one.
  const latest = payments.at(-1);
  const of = (id: string) => payments.find((p) => p.id === id) ?? latest;
  const leftOf = (id: string) => {
    const p = of(id);
    return p ? refundableOf(p) : 0;
  };
  const byHand = useRef(false);
  const form = useOrderForm({
    ...rest,
    order,
    act: "refund",
    initial: { payment: latest?.id ?? "", amount: latest ? typed(refundableOf(latest)) : "", reason: "", notify: true },
    check({ payment, amount }): FieldErrors {
      const left = fromMinor(leftOf(payment), currency);
      const n = plain(amount);
      if (n === null || isZero(n) || places(n) > digitsOf(currency)) return { amount: t.codes.errors.bad_number };
      return compare(n, left) > 0 ? { amount: o.noMore(f.money(left, currency)) } : {};
    },
    run({ payment, amount, reason, notify }, version) {
      const p = of(payment);
      byHand.current = !!p && isByHand(p.module);
      return api.refundOrder({ id: order.id, body: { version, payment: p?.id, amount: plain(amount), reason, notify } });
    },
    // A payment system is asked in the background, so all that can be said is that it has been asked.
    done: () => (byHand.current ? o.refundWritten : o.refundAsked),
  });
  const chosen = of(form.values.payment);
  const left = chosen ? refundableOf(chosen) : 0;
  const delivery = order.charges.filter((c) => c.kind === "shipping").reduce((n, c) => n + c.gross_minor, 0);
  return (
    <Dialog title={o.refundTitle(order.number)} onClose={rest.onClose}>
      <Form form={form} action={o.refundAction} always extra={<Button onClick={rest.onClose}>{t.common.cancel}</Button>}>
        {chosen && <p>{isByHand(chosen.module) ? o.refundByHand : o.refundAuto}</p>}
        {chosen?.test && <Callout tone="info">{o.testMoney}</Callout>}
        {chosen && payments.length > 1 && (
          <SelectField
            label={o.refundWhich}
            value={chosen.id}
            onChange={(id) => {
              form.set("payment", id);
              form.set("amount", typed(leftOf(id)));
            }}
          >
            {payments.map((p) => (
              <option key={p.id} value={p.id}>
                {o.paymentChoice(p.name || o.byHandName, money(p.captured_minor), money(refundableOf(p)))}
              </option>
            ))}
          </SelectField>
        )}
        <div className="stack-s">
          <TextField
            label={o.refundAmount(currency)}
            hint={o.refundLeft(money(left))}
            inputMode="decimal"
            autoComplete="off"
            {...form.field("amount")}
          />
          <fieldset className="row">
            <legend className="sr-only">{o.quickAmounts}</legend>
            <Button onClick={() => form.set("amount", typed(left))}>{o.refundAll}</Button>
            {delivery > 0 && left > delivery && (
              <Button onClick={() => form.set("amount", typed(left - delivery))}>{o.withoutDelivery}</Button>
            )}
          </fieldset>
        </div>
        <AreaField label={o.reason} hint={o.reasonHint} optional maxLength={500} {...form.field("reason")} />
        <Notify order={order} value={form.values.notify} onChange={(on) => form.set("notify", on)} />
      </Form>
    </Dialog>
  );
}
