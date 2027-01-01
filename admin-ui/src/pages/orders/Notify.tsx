import { useQuery } from "@tanstack/react-query";
import type { OrderView } from "../../api/client.gen";
import { mailQuery } from "../../api/queries";
import { useCanIn } from "../../app/access";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { CheckField } from "../../ui/Field";

/** Where the letter goes. Says beforehand if it cannot go anywhere. */
export function LetterHint({ order }: { order: OrderView }) {
  const { t } = useI18n();
  const o = t.orders;
  const mail = useQuery({ ...mailQuery(order.store), enabled: useCanIn()(order.store, "setting.read") });
  if (mail.data?.ready !== false) return o.notifyHint(order.email);
  return (
    <>
      {o.noMail} <Link to={`/mail?store=${order.store}`}>{o.setUpMail}</Link>
    </>
  );
}

interface Props {
  order: OrderView;
  value: boolean;
  onChange: (on: boolean) => void;
}
/** Whether the customer gets a letter about it. */
export function Notify({ order, value, onChange }: Props) {
  const { t } = useI18n();
  return <CheckField label={t.orders.notify} hint={<LetterHint order={order} />} value={value} onChange={onChange} />;
}
