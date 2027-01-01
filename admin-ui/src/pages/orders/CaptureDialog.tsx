import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Dialog } from "../../ui/Dialog";
import { Form } from "../../ui/Page";
import { capturableOf } from "./state";
import { type ActProps, useOrderForm } from "./useOrderForm";

/** Takes the money that is only held on the card of the customer, all of it. */
export function CaptureDialog({ order, ...rest }: ActProps) {
  const { t, f } = useI18n();
  const o = t.orders;
  const payment = capturableOf(order);
  const form = useOrderForm({
    ...rest,
    order,
    act: "capture",
    initial: {},
    run: (_, version) => api.captureOrder({ id: order.id, body: { version } }),
    done: o.captureAsked,
  });
  return (
    <Dialog title={o.captureTitle(order.number)} onClose={rest.onClose}>
      <Form form={form} action={o.capture} always extra={<Button onClick={rest.onClose}>{t.common.cancel}</Button>}>
        {payment?.test && <Callout tone="info">{o.testMoney}</Callout>}
        <p>{o.captureText(f.minor(payment?.authorized_minor ?? 0, order.currency))}</p>
      </Form>
    </Dialog>
  );
}
