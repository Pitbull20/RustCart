import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Dialog } from "../../ui/Dialog";
import { AreaField } from "../../ui/Field";
import { Form } from "../../ui/Page";
import { Notify } from "./Notify";
import { receivedOf } from "./state";
import { type ActProps, useOrderForm } from "./useOrderForm";

export function CancelDialog({ order, ...rest }: ActProps) {
  const { t, f } = useI18n();
  const o = t.orders;
  const received = receivedOf(order);
  const form = useOrderForm({
    ...rest,
    order,
    act: "cancel",
    initial: { reason: "", notify: true },
    run: ({ reason, notify }, version) => api.cancelOrder({ id: order.id, body: { version, reason, notify } }),
    done: o.cancelled,
  });
  return (
    <Dialog title={o.cancelTitle(order.number)} onClose={rest.onClose}>
      <Form form={form} action={o.cancelAction} look="danger" always extra={<Button onClick={rest.onClose}>{o.keep}</Button>}>
        <p>{o.cancelText}</p>
        {received > 0 && (
          <Callout tone="warn" title={o.cancelMoney(f.minor(received, order.currency))}>
            {o.cancelMoneyText}
          </Callout>
        )}
        <AreaField label={o.reason} hint={o.reasonHint} optional maxLength={500} {...form.field("reason")} />
        <Notify order={order} value={form.values.notify} onChange={(on) => form.set("notify", on)} />
      </Form>
    </Dialog>
  );
}
