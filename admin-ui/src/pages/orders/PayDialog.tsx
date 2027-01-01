import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { compare, isZero, places, plain } from "../../lib/decimal";
import type { FieldErrors } from "../../lib/form";
import { digitsOf, fromMinor } from "../../lib/money";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { Form } from "../../ui/Page";
import { Notify } from "./Notify";
import { COD, owedOf } from "./state";
import { type ActProps, useOrderForm } from "./useOrderForm";

/** The money has come: from the courier or to the bank account. */
export function PayDialog({ order, ...rest }: ActProps) {
  const { t, f } = useI18n();
  const o = t.orders;
  const { currency } = order;
  const owed = fromMinor(owedOf(order), currency);
  const form = useOrderForm({
    ...rest,
    order,
    act: "pay",
    initial: {
      amount: f.typed(owed),
      note: "",
      // Whoever has just paid the courier knows it without a letter.
      notify: order.payments[0]?.module !== COD,
    },
    check({ amount }): FieldErrors {
      const n = plain(amount);
      if (n === null || isZero(n) || places(n) > digitsOf(currency)) return { amount: t.codes.errors.bad_number };
      return compare(n, owed) > 0 ? { amount: o.noMore(f.money(owed, currency)) } : {};
    },
    run: ({ amount, note, notify }, version) =>
      api.payOrder({ id: order.id, body: { version, amount: plain(amount), note, notify } }),
    done: o.paid,
  });
  return (
    <Dialog title={o.payTitle(order.number)} onClose={rest.onClose}>
      <Form form={form} action={o.pay} always extra={<Button onClick={rest.onClose}>{t.common.cancel}</Button>}>
        <TextField
          label={o.amount(currency)}
          hint={o.amountLeft(f.money(owed, currency))}
          inputMode="decimal"
          autoComplete="off"
          {...form.field("amount")}
        />
        <TextField label={o.note} hint={o.noteHint} optional autoComplete="off" maxLength={500} {...form.field("note")} />
        <Notify order={order} value={form.values.notify} onChange={(on) => form.set("notify", on)} />
      </Form>
    </Dialog>
  );
}
