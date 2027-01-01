import { useRef } from "react";
import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { compare, isZero, places, plain } from "../../lib/decimal";
import type { FieldErrors } from "../../lib/form";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { Form } from "../../ui/Page";
import { Picture } from "../../ui/Picture";
import { carrierFor, rememberCarrier } from "./carriers";
import { Notify } from "./Notify";
import css from "./Order.module.css";
import { isPickup, leftOf } from "./state";
import { type ActProps, useOrderForm } from "./useOrderForm";

/** A parcel, or the goods that the customer has come for. */
export function ShipDialog({ order, ...rest }: ActProps) {
  const { t, f } = useI18n();
  const o = t.orders;
  const pickup = isPickup(order);
  const way = order.charges.find((c) => c.kind === "shipping")?.name ?? "";
  const lines = order.lines.filter((l) => !isZero(leftOf(l)));
  const sent = useRef<string[]>([]);
  const form = useOrderForm({
    ...rest,
    order,
    act: "ship",
    initial: {
      qty: Object.fromEntries(lines.map((l) => [l.id, f.typed(leftOf(l))])) as Record<string, string>,
      carrier: pickup ? "" : (order.shipments.at(-1)?.carrier ?? carrierFor(way)),
      tracking_no: "",
      tracking_url: "",
      notify: true,
    },
    check({ qty }) {
      const wrong: FieldErrors = {};
      for (const l of lines) {
        const n = plain(qty[l.id]?.trim() || "0");
        if (n === null || places(n) > 3) wrong[`qty.${l.id}`] = t.codes.errors.bad_number;
        else if (compare(n, leftOf(l)) > 0) wrong[`qty.${l.id}`] = o.noMore(f.typed(leftOf(l)));
      }
      const none = lines.every((l) => !qty[l.id]?.trim() || isZero(plain(qty[l.id] ?? "") ?? "1"));
      return none ? { [`qty.${lines[0]?.id}`]: o.nothingChosen } : wrong;
    },
    async run({ qty, notify, carrier, tracking_no, tracking_url }, version) {
      const all = lines.map((l) => ({ line: l.id, qty: plain(qty[l.id]?.trim() || "0") ?? "0" })).filter((l) => !isZero(l.qty));
      sent.current = all.map((l) => l.line);
      await api.shipOrder({ id: order.id, body: { version, lines: all, carrier, tracking_no, tracking_url, notify } });
      if (!pickup) rememberCarrier(way, carrier.trim());
    },
    // `lines.1.qty` is the second of those that have been sent, not of those on the screen.
    fieldOf(e) {
      const n = /^lines\.(\d+)/.exec(e.field ?? "")?.[1];
      return n ? `qty.${sent.current[Number(n)]}` : undefined;
    },
    done: pickup ? o.handedDone : o.shipped,
  });
  const v = form.values;
  return (
    <Dialog title={pickup ? o.handTitle(order.number) : o.shipTitle(order.number)} onClose={rest.onClose} wide>
      <Form
        form={form}
        action={pickup ? o.hand : o.ship}
        always
        extra={<Button onClick={rest.onClose}>{t.common.cancel}</Button>}
      >
        <fieldset className="stack-s">
          <legend className="strong">{pickup ? o.handGoods : o.shipGoods}</legend>
          <ul className={css.toShip}>
            {lines.map((l) => {
              const name = [l.name, ...l.options].join(", ");
              return (
                <li key={l.id}>
                  <Picture id={l.media_id} />
                  <span>
                    {l.name}
                    <span className="small soft">{[...l.options, l.sku && o.sku(l.sku)].filter(Boolean).join(" · ")}</span>
                  </span>
                  <div className={css.howMany}>
                    <TextField
                      label={o.howMany(name)}
                      hideLabel
                      inputMode="decimal"
                      autoComplete="off"
                      value={v.qty[l.id] ?? ""}
                      onChange={(n) => form.update("qty", (all) => ({ ...all, [l.id]: n }), `qty.${l.id}`)}
                      error={form.error(`qty.${l.id}`)}
                    />
                    <span className="soft nums">{o.outOf(f.typed(leftOf(l)))}</span>
                  </div>
                </li>
              );
            })}
          </ul>
          <p className="small soft">{o.offStock}</p>
        </fieldset>
        {!pickup && (
          <div className={css.pair}>
            <TextField
              label={o.carrier}
              hint={o.carrierHint}
              optional
              {...form.field("carrier")}
              autoComplete="on"
              maxLength={100}
            />
            <TextField label={o.trackingNo} optional autoComplete="off" maxLength={100} {...form.field("tracking_no")} />
          </div>
        )}
        {!pickup && (
          <TextField
            label={o.trackingUrl}
            hint={o.trackingUrlHint}
            optional
            wide
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
            {...form.field("tracking_url")}
          />
        )}
        <Notify order={order} value={v.notify} onChange={(on) => form.set("notify", on)} />
      </Form>
    </Dialog>
  );
}
