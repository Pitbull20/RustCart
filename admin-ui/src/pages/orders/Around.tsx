import { ExternalLink } from "lucide-react";
import type { OrderShipment, OrderView } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { Badge, CopyButton, Facts } from "../../ui/Bits";
import { Card } from "../../ui/Page";
import { GoodsBadge } from "./Badges";
import { ANY, addressOf } from "./filter";
import css from "./Order.module.css";
import { Payments } from "./Payments";
import { addressLines, isPickup } from "./state";

/** Everything about the order besides the goods. */
export function Around({ order }: { order: OrderView }) {
  return (
    <>
      <Delivery order={order} />
      <Payments order={order} />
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
