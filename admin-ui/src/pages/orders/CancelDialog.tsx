import * as api from "../../api/client.gen";
import { useCanIn } from "../../app/access";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Dialog } from "../../ui/Dialog";
import { AreaField, CheckField } from "../../ui/Field";
import { Form } from "../../ui/Page";
import { Notify } from "./Notify";
import { heldOf, isByHand, receivedOf, refundableOf } from "./state";
import { type ActProps, useOrderForm } from "./useOrderForm";

export function CancelDialog({ order, ...rest }: ActProps) {
  const { t, f } = useI18n();
  const o = t.orders;
  const takes = useCanIn()(order.store, "payment.write");
  const money = (n: number) => f.minor(n, order.currency);
  const received = receivedOf(order);
  const held = heldOf(order);
  // What the server would give back: not what has been asked for already.
  const paid = order.payments.filter((p) => refundableOf(p) > 0);
  const refundable = paid.reduce((n, p) => n + refundableOf(p), 0);
  const offered = takes && refundable > 0;
  const form = useOrderForm({
    ...rest,
    order,
    act: "cancel",
    initial: { reason: "", notify: true, refund: true },
    run: ({ reason, notify, refund }, version) =>
      api.cancelOrder({ id: order.id, body: { version, reason, notify, refund: offered && refund } }),
    done: o.cancelled,
  });
  return (
    <Dialog title={o.cancelTitle(order.number)} onClose={rest.onClose}>
      <Form form={form} action={o.cancelAction} look="danger" always extra={<Button onClick={rest.onClose}>{o.keep}</Button>}>
        <p>{o.cancelText}</p>
        {offered && (
          <CheckField
            label={o.cancelRefund(money(refundable))}
            hint={
              <>
                {paid.some((p) => !isByHand(p.module)) && <p>{o.cancelRefundAuto}</p>}
                {paid.some((p) => isByHand(p.module)) && <p>{o.cancelRefundByHand}</p>}
                {!form.values.refund && <p>{o.cancelKeepsMoney}</p>}
              </>
            }
            {...form.field("refund")}
          />
        )}
        {!takes && received > 0 && (
          <Callout tone="warn" title={o.cancelMoney(money(received))}>
            {o.cancelMoneyText}
          </Callout>
        )}
        {held > 0 && <Callout tone="info">{o.cancelHeld(money(held))}</Callout>}
        <AreaField label={o.reason} hint={o.reasonHint} optional maxLength={500} {...form.field("reason")} />
        <Notify order={order} value={form.values.notify} onChange={(on) => form.set("notify", on)} />
      </Form>
    </Dialog>
  );
}
