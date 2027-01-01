import type { OrderLine, OrderView } from "../../api/client.gen";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { isZero } from "../../lib/decimal";
import { Link } from "../../lib/router";
import { Card } from "../../ui/Page";
import { Picture } from "../../ui/Picture";
import { type Column, Table } from "../../ui/Table";
import css from "./Order.module.css";
import { fullOf, isPickup, sumsOf } from "./state";

/** What has been bought and what it has come to. */
export function Goods({ order }: { order: OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const { inside } = sumsOf(order);
  const linked = useCan()("catalog.read");
  const progress = isPickup(order) ? o.handed : o.sent;
  const columns: Column<OrderLine>[] = [
    {
      head: o.product,
      cell: (l) => (
        <div className={css.thing}>
          <Picture id={l.media_id} />
          <div>
            {linked ? (
              <Link className="strong" to={`/products/${l.product}`}>
                {l.name}
              </Link>
            ) : (
              <span className="strong">{l.name}</span>
            )}
            {l.options.length > 0 && <div>{l.options.join(", ")}</div>}
            {l.sku && <div className="small soft">{o.sku(l.sku)}</div>}
            {l.kind === "physical" && order.fulfillment_status === "partial" && (
              <div className={`small ${isZero(l.shipped) ? "soft" : css.sent}`}>
                {progress(f.typed(l.shipped), f.typed(l.qty))}
              </div>
            )}
          </div>
        </div>
      ),
    },
    {
      head: o.qty,
      end: true,
      cell: (l) => f.typed(l.qty),
    },
    {
      head: inside === null ? o.price : inside ? o.priceWith : o.priceWithout,
      end: true,
      cell: (l) => f.money(l.unit_price, order.currency),
    },
    { head: o.sum, end: true, cell: (l) => f.minor(fullOf(order, l), order.currency) },
  ];
  return (
    <Card bare>
      <div className={css.lines}>
        <Table label={o.goodsSum} rows={order.lines} rowKey={(l) => l.id} columns={columns} />
      </div>
      <Sums order={order} />
    </Card>
  );
}

export function Sums({ order }: { order: OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const money = (n: number) => f.minor(n, order.currency);
  const { goods, charges, inside } = sumsOf(order);
  const taxes = order.taxes.filter((x) => x.amount_minor > 0);
  return (
    <dl className={css.sums}>
      <div>
        <dt>{o.goodsSum}</dt>
        <dd>{money(goods)}</dd>
      </div>
      {order.discounts.map((d, n) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: an order does not change them
        <div key={n}>
          <dt>{o.discount(d.label, d.code)}</dt>
          <dd>−{money(d.amount_minor)}</dd>
        </div>
      ))}
      {charges.map((c, n) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: an order does not change them
        <div key={n}>
          <dt>{c.name}</dt>
          <dd>{c.amount === 0 ? o.free : money(c.amount)}</dd>
        </div>
      ))}
      {inside === false &&
        taxes.map((x) => (
          <div key={x.name + x.percent + x.country}>
            <dt>{x.name}</dt>
            <dd>{money(x.amount_minor)}</dd>
          </div>
        ))}
      <div className={css.grand}>
        <dt>{o.grand}</dt>
        <dd>{money(order.total_minor)}</dd>
      </div>
      {inside &&
        taxes.map((x) => (
          <div key={x.name + x.percent + x.country} className="small soft">
            <dt>{o.taxInside(x.name)}</dt>
            <dd>{money(x.amount_minor)}</dd>
          </div>
        ))}
    </dl>
  );
}
