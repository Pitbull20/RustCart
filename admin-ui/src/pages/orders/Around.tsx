import { ExternalLink } from "lucide-react";
import type { OrderShipment, OrderView } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { Badge, CopyButton, Facts } from "../../ui/Bits";
import { Callout } from "../../ui/Callout";
import { Card } from "../../ui/Page";
import { GoodsBadge, MoneyBadge } from "./Badges";
import { ANY, addressOf } from "./filter";
import css from "./Order.module.css";
import { addressLines, isPickup, owedOf, receivedOf } from "./state";

/** Everything about the order besides the goods. */
export function Around({ order }: { order: OrderView }) {
  return (
    <>
      <Delivery order={order} />
      <Payment order={order} />
      <Customer order={order} />
    </>
  );
}

function Delivery({ order }: { order: OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const pickup = isPickup(order);
  const way = order.charges.find((c) => c.kind === "shipping")?.name;
  const lines = addressLines(order.address, f.country);
  return (
    <Card title={o.delivery} actions={<GoodsBadge order={order} pickup={pickup} />}>
      <div className="stack">
        {way && <p className="strong">{way}</p>}
        {order.address.kind === "none" && <p className="soft">{o.nothingToBring}</p>}
        {pickup && <p>{o.pickup}</p>}
        {order.address.kind !== "none" && !pickup && (
          <div className="stack-s">
            <address className={css.address}>
              {lines.map((l, n) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: lines of one address
                <div key={n}>{l}</div>
              ))}
            </address>
            <div>
              <CopyButton text={[...lines, order.phone].filter(Boolean).join("\n")} label={o.copyAddress} />
            </div>
          </div>
        )}
        {order.shipments.length > 0 && (
          <section className="stack-s">
            <h3>{pickup ? o.handedOver : o.parcels}</h3>
            <ol className={css.parcels}>
              {order.shipments.map((s) => (
                <li key={s.id}>
                  <Parcel order={order} shipment={s} />
                </li>
              ))}
            </ol>
          </section>
        )}
      </div>
    </Card>
  );
}
function Parcel({ order, shipment: s }: { order: OrderView; shipment: OrderShipment }) {
  const { t, f } = useI18n();
  const o = t.orders;
  // The server takes only such addresses, but a link is no place to rely on that.
  const url = /^https?:\/\//i.test(s.tracking_url) ? s.tracking_url : "";
  const name = [s.carrier, s.tracking_no].filter(Boolean).join(", ");
  const inside = s.lines.map(({ line, qty }) => {
    const l = order.lines.find((x) => x.id === line);
    return `${l ? [l.name, ...l.options.map((x) => x.split(": ").at(-1))].join(", ") : ""} × ${f.typed(qty)}`;
  });
  return (
    <>
      {(name || url) &&
        (url ? (
          <a href={url} target="_blank" rel="noreferrer" className={css.out}>
            {name || o.trackingUrl}
            <ExternalLink size={14} aria-hidden="true" />
          </a>
        ) : (
          <span>{name}</span>
        ))}
      {s.state !== "in_transit" && !isPickup(order) && <Badge tone="neutral">{named(o.parcelStates, s.state)}</Badge>}
      {s.shipped_at && (
        <time className="small soft" dateTime={s.shipped_at} title={f.dateTime(s.shipped_at)}>
          {f.when(s.shipped_at)}
        </time>
      )}
      {/* One parcel with everything says nothing new. */}
      {(order.shipments.length > 1 || order.fulfillment_status === "partial") && (
        <ul className="small">
          {inside.map((x) => (
            <li key={x}>{x}</li>
          ))}
        </ul>
      )}
    </>
  );
}

function Payment({ order }: { order: OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const money = (n: number) => f.minor(n, order.currency);
  const received = receivedOf(order);
  const back = order.payments.reduce((n, p) => n + p.refunded_minor, 0);
  const owed = order.state === "cancelled" ? 0 : owedOf(order);
  const over = received - order.total_minor;
  return (
    <Card title={o.payment} actions={<MoneyBadge order={order} />}>
      <div className="stack">
        {order.payments.map((p) => (
          <p key={p.id} className="strong">
            {p.name}
          </p>
        ))}
        <Facts
          rows={[
            [o.grand, money(order.total_minor)],
            [o.received, received > 0 && money(received)],
            [o.refunded, back > 0 && money(back)],
            [o.left, owed > 0 && received > 0 && <span className="strong">{money(owed)}</span>],
            [o.over, over > 0 && order.payment_status === "overpaid" && <span className="strong">{money(over)}</span>],
          ]}
        />
        {order.state === "cancelled" && received > 0 && <Callout tone="warn">{o.giveBack}</Callout>}
        {order.payment_due_at && owed > 0 && <p className="small soft">{o.dueAt(f.when(order.payment_due_at))}</p>}
      </div>
    </Card>
  );
}

function Customer({ order }: { order: OrderView }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const { address: a } = order;
  return (
    <Card title={o.customer}>
      <div className="stack">
        <div>
          <p className="strong">{a.name || order.email}</p>
          {a.company && <p>{[a.company, a.tax_number].filter(Boolean).join(", ")}</p>}
        </div>
        <ul className={css.reach}>
          {order.phone && (
            <li>
              <a href={`tel:${order.phone.replace(/[^\d+]/g, "")}`} aria-label={`${o.phone}: ${order.phone}`}>
                {order.phone}
              </a>
            </li>
          )}
          <li>
            <a href={`mailto:${order.email}`} aria-label={`${o.email}: ${order.email}`}>
              {order.email}
            </a>
          </li>
        </ul>
        <Facts
          rows={[
            [
              o.earlier,
              order.earlier > 0 ? (
                <Link key="earlier" to={addressOf({ ...ANY, q: order.email })}>
                  {o.earlierCount(order.earlier)}
                </Link>
              ) : (
                <span key="first" className="soft">
                  {o.firstOrder}
                </span>
              ),
            ],
            [o.letters, f.language(order.locale)],
            [o.ip, order.customer_ip && <span className="mono">{order.customer_ip}</span>],
          ]}
        />
      </div>
    </Card>
  );
}
