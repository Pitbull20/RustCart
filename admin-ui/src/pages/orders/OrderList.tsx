import { useQueries, useQuery } from "@tanstack/react-query";
import { SearchX, Settings2, ShoppingBag } from "lucide-react";
import { useCallback } from "react";
import type { OrderRow, StoreView } from "../../api/client.gen";
import { ordersQuery, sellingQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Link, navigate, useLocation } from "../../lib/router";
import { Badge } from "../../ui/Bits";
import { Button, LinkButton } from "../../ui/Button";
import { SelectField } from "../../ui/Field";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { SearchField } from "../../ui/SearchField";
import { type Column, Table } from "../../ui/Table";
import { useStores } from "../catalog/StoresField";
import { GoodsBadge, MoneyBadge, StateBadge } from "./Badges";
import { ANY, addressOf, conditions, type Filter, ONLY, readFilter, SIZE } from "./filter";
import { setLastList } from "./lastList";
import css from "./OrderList.module.css";

export default function OrderList() {
  const { t, f } = useI18n();
  const o = t.orders;
  const { query } = useLocation();
  const filter = readFilter(query);
  const address = addressOf(filter);
  setLastList(address);
  const orders = useQuery(ordersQuery(conditions(filter)));
  const stores = useStores() ?? [];
  const change = (part: Partial<Filter>) =>
    void navigate(addressOf({ ...filter, page: 1, ...part }), { replace: true, stay: true });
  // The search waits for a pause in typing, and by then the address may have changed.
  const search = useCallback((q: string) => {
    const now = readFilter(new URLSearchParams(location.search));
    void navigate(addressOf({ ...now, q, page: 1 }), { replace: true, stay: true });
  }, []);
  const counts = orders.data?.counts;
  return (
    <>
      <PageHeader title={o.title} />
      <Card bare>
        <nav className={css.tabs} aria-label={o.which}>
          {ONLY.map((only) => {
            const count = only === "to_ship" || only === "unpaid" || only === "money_left" ? counts?.[only] : undefined;
            // There is nearly never anything in it, and then it would only be in the way.
            if (only === "money_left" && !count && filter.only !== only) return null;
            return (
              <Link
                key={only}
                to={addressOf({ ...filter, only, page: 1 })}
                aria-current={only === filter.only ? "page" : undefined}
              >
                {o.only[only]}
                {count ? <span className={css.count}>{f.number(count)}</span> : null}
              </Link>
            );
          })}
        </nav>
        <div className={css.tools}>
          <SearchField label={o.find} value={filter.q} onChange={search} />
          {(stores.length > 1 || filter.store) && (
            <SelectField label={o.store} hideLabel value={filter.store} onChange={(store) => change({ store })}>
              <option value="">{o.allStores}</option>
              {stores.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name}
                </option>
              ))}
            </SelectField>
          )}
        </div>
        <Loaded query={orders}>
          {({ items, total }) => {
            if (!items.length) return <Nothing filter={filter} total={total} stores={stores} />;
            const first = (filter.page - 1) * SIZE + 1;
            return (
              <div className={css.list} data-old={orders.isPlaceholderData || undefined}>
                <Rows items={items} stores={stores} />
                {total > SIZE && (
                  <nav className={css.pages} aria-label={o.title}>
                    <span className="soft nums">
                      {o.shown(f.number(first), f.number(first + items.length - 1), f.number(total))}
                    </span>
                    <span className="row">
                      <Button
                        idle={filter.page === 1}
                        onClick={() => void navigate(addressOf({ ...filter, page: filter.page - 1 }))}
                      >
                        {o.previous}
                      </Button>
                      <Button
                        idle={filter.page * SIZE >= total}
                        onClick={() => void navigate(addressOf({ ...filter, page: filter.page + 1 }))}
                      >
                        {o.next}
                      </Button>
                    </span>
                  </nav>
                )}
              </div>
            );
          }}
        </Loaded>
      </Card>
    </>
  );
}

function Rows({ items, stores }: { items: OrderRow[]; stores: StoreView[] }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const storeOf = (id: string) => (stores.length > 1 ? stores.find((s) => s.id === id)?.name : undefined);
  const columns: Column<OrderRow>[] = [
    {
      head: o.number,
      cell: (r) => (
        <>
          <Link className="strong" to={`/orders/${r.id}`}>
            {r.number}
          </Link>
          {r.test && (
            <div>
              <Badge tone="info">{o.testOrder}</Badge>
            </div>
          )}
          {storeOf(r.store) && <div className="small soft">{storeOf(r.store)}</div>}
        </>
      ),
    },
    {
      head: o.placed,
      cell: (r) => (
        <time dateTime={r.placed_at} title={f.dateTime(r.placed_at)}>
          {f.when(r.placed_at)}
        </time>
      ),
    },
    { head: o.customer, cell: (r) => r.name || r.email },
    { head: o.total, end: true, cell: (r) => <span className={css.sum}>{f.minor(r.total_minor, r.currency)}</span> },
    {
      head: o.payment,
      cell: (r) => (
        <div className={css.state}>
          {(r.state !== "cancelled" || r.payment_status !== "unpaid") && <MoneyBadge order={r} />}
          {r.payment && <span className="small soft">{r.payment}</span>}
        </div>
      ),
    },
    {
      head: o.delivery,
      cell: (r) => (
        <div className={css.state}>
          {r.state === "cancelled" ? <StateBadge state={r.state} /> : <GoodsBadge order={r} pickup={r.place === "pickup"} />}
          {r.shipping && <span className="small soft">{r.shipping}</span>}
        </div>
      ),
    },
  ];
  return <Table label={o.title} rows={items} rowKey={(r) => r.id} columns={columns} />;
}

function Nothing({ filter, total, stores }: { filter: Filter; total: number; stores: StoreView[] }) {
  const { t } = useI18n();
  const o = t.orders;
  if (filter.q || (total > 0 && filter.page > 1)) {
    return (
      <Empty icon={SearchX} title={o.nothing}>
        <p>{o.nothingText}</p>
        <LinkButton to={addressOf({ ...ANY, store: filter.store })}>{o.showAll}</LinkButton>
      </Empty>
    );
  }
  if (filter.only === "all") return <NoOrders stores={filter.store ? stores.filter((s) => s.id === filter.store) : stores} />;
  return (
    <Empty icon={ShoppingBag} title={o.none[filter.only]}>
      <p>{o.noneText[filter.only]}</p>
    </Empty>
  );
}

/** Nobody has ordered anything. It may be that nobody can. */
function NoOrders({ stores }: { stores: StoreView[] }) {
  const { t, f } = useI18n();
  const o = t.orders;
  const selling = useQueries({ queries: stores.map((s) => sellingQuery(s.id)) });
  const unready = stores.flatMap((store, n) => {
    const now = selling[n]?.data;
    const missing = (["shippings", "payments"] as const).filter((what) => now && !now[what].some((m) => m.enabled));
    return missing.length ? [{ store, missing }] : [];
  });
  if (!unready.length) {
    return (
      <Empty icon={ShoppingBag} title={o.none.all}>
        <p>{o.noneText.all}</p>
      </Empty>
    );
  }
  return (
    <Empty icon={ShoppingBag} title={o.notReady}>
      {unready.map(({ store, missing }) => (
        <p key={store.id}>{o.notReadyText(f.list(missing.map((m) => o.missing[m])), stores.length > 1 ? store.name : "")}</p>
      ))}
      <LinkButton look="main" icon={Settings2} to={`/selling?store=${unready[0]?.store.id}`}>
        {o.setUp}
      </LinkButton>
    </Empty>
  );
}
