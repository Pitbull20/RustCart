import type { OrderView } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { isZero } from "../../lib/decimal";
import { useStores } from "../catalog/StoresField";
import { Sums } from "./Goods";
import css from "./Order.module.css";
import { addressLines, COD, fullOf, heldOf, isPickup, owedOf, sumsOf } from "./state";

/** What is put into the box. It is never seen on the screen: a sheet of paper needs neither buttons nor history. */
export function Slip({ order }: { order: OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const store = useStores()?.find((s) => s.id === order.store);
  const { inside } = sumsOf(order);
  const way = order.charges.find((c) => c.kind === "shipping")?.name;
  const owed = owedOf(order);
  const payment = order.payments[0];
  return (
    <div className={css.slip}>
      <header>
        <div>
          <p className={css.slipTitle}>{o.one(order.number)}</p>
          <p>{o.slip.date(f.date(order.placed_at))}</p>
        </div>
        {store && <strong>{store.name}</strong>}
      </header>
      <section>
        <div>
          <h2>{o.slip.to}</h2>
          {addressLines(order.address, f.country).map((l, n) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: lines of one address
            <p key={n}>{l}</p>
          ))}
          {order.phone && <p>{order.phone}</p>}
        </div>
        <div>
          <h2>{o.delivery}</h2>
          <p>{way ?? o.goods.not_required}</p>
          {isPickup(order) && <p>{o.pickup}</p>}
          <h2>{o.payment}</h2>
          <p>{payment?.name}</p>
          <p>
            {owed === 0 ? (
              o.slip.paid
            ) : heldOf(order) >= owed ? (
              o.slip.held
            ) : payment?.module === COD ? (
              <>
                {o.slip.toPay}: <strong>{f.minor(owed, order.currency)}</strong>
              </>
            ) : (
              o.slip.notPaid
            )}
          </p>
        </div>
      </section>
      <table>
        <thead>
          <tr>
            <th scope="col">{o.product}</th>
            <th scope="col">{o.qty}</th>
            <th scope="col">{inside === null ? o.price : inside ? o.priceWith : o.priceWithout}</th>
            <th scope="col">{o.sum}</th>
          </tr>
        </thead>
        <tbody>
          {order.lines.map((l) => (
            <tr key={l.id}>
              <td>
                <strong>{l.name}</strong>
                {l.options.length > 0 && <>, {l.options.join(", ")}</>}
                {l.sku && <div>{o.sku(l.sku)}</div>}
              </td>
              <td>
                {f.typed(l.qty)}
                {!isZero(l.shipped) && order.fulfillment_status === "partial" && (
                  <div>{o.sent(f.typed(l.shipped), f.typed(l.qty))}</div>
                )}
              </td>
              <td>{f.money(l.unit_price, order.currency)}</td>
              <td>{f.minor(fullOf(order, l), order.currency)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <Sums order={order} />
      {order.comment && (
        <div className={css.said}>
          <h2>{o.comment}</h2>
          <p>{order.comment}</p>
        </div>
      )}
    </div>
  );
}
