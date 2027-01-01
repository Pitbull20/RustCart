import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Dialog } from "../../ui/Dialog";
import { Form } from "../../ui/Page";
import { capturableOf, owedOf } from "./state";
import { type ActProps, useOrderForm } from "./useOrderForm";

/** Takes the money that is only held on the card of the customer: as much as is left to pay. */
export function CaptureDialog({ order, ...rest }: ActProps) {
  const { t, f } = useI18n();
  const o = t.orders;
  const payment = capturableOf(order);
  const held = payment?.authorized_minor ?? 0;
  const sum = Math.min(held, owedOf(order));
  const money = (n: number) => f.minor(n, order.currency);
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
        <p>{sum === held ? o.captureText(money(held)) : o.captureRest(money(sum), money(held))}</p>
      </Form>
    </Dialog>
  );
}
