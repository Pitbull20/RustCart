import { useQuery } from "@tanstack/react-query";
import { Download, Package, Plus, SearchX, Upload } from "lucide-react";
import { useCallback, useState } from "react";
import * as api from "../../api/client.gen";
import { productsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { kept, Link, navigate, useLocation } from "../../lib/router";
import { Button, LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { CatalogGate } from "../catalog/Catalog";
import { BulkBar } from "./bulk/BulkBar";
import { ExportDialog } from "./ExportDialog";
import { Filters } from "./Filters";
import { ANY, addressOf, conditions, countOf, type Filter, readFilter } from "./filter";
import css from "./ProductList.module.css";
import { ProductTable } from "./ProductTable";

const SIZE = 50;
export default function ProductList() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.products.title}>
      <List />
    </CatalogGate>
  );
}

/** Beginnings of the pages before this one. The server only knows how to go forward. */
interface Trail {
  trail: string[];
}

function List() {
  const { t, f } = useI18n();
  const l = t.products.list;
  const editable = useCan()("catalog.write");
  const { query } = useLocation();
  const filter = readFilter(query);
  const cursor = query.get("cursor") ?? undefined;
  const { trail = [] } = kept<Trail>();
  const wanted = conditions(filter);
  const products = useQuery(productsQuery({ ...wanted, sort: filter.sort, cursor, limit: SIZE }));
  const [exporting, setExporting] = useState(false);

  // Other conditions are another list, and what was selected in the old one could not be seen any more.
  const key = JSON.stringify(wanted);
  const [selection, setSelection] = useState({ key, ids: new Set<string>() as ReadonlySet<string> });
  const chosen = selection.key === key ? selection.ids : new Set<string>();
  const choose = (ids: Iterable<string>) => setSelection({ key, ids: new Set(ids) });
  const all = useAction(() => api.productIds(wanted), choose);

  const change = useCallback((next: Filter) => void navigate(addressOf(next), { replace: true, stay: true }), []);
  const page = products.data;
  const total = page && (page.total_is_partial ? l.moreThan(f.number(page.total)) : f.number(page.total));
  const nothing = page?.total === 0 && !countOf(filter) && !filter.q;
  const create = editable && (
    <LinkButton look="main" icon={Plus} to="/products/new">
      {t.products.create}
    </LinkButton>
  );
  const bringIn = editable && (
    <LinkButton icon={Upload} to="/products/import">
      {t.products.import}
    </LinkButton>
  );
  return (
    <>
      <PageHeader title={t.products.title}>
        {page && !nothing && (
          <>
            <Button icon={Download} onClick={() => setExporting(true)}>
              {t.products.export}
            </Button>
            {bringIn}
            {create}
          </>
        )}
      </PageHeader>
      <Card bare>
        {!nothing && <Filters filter={filter} onChange={change} />}
        {(filter.uses || filter.direct) && !filter.status && <Archived filter={filter} />}
        <Loaded query={products}>
          {({ items, next }) => {
            if (nothing) {
              return (
                <Empty icon={Package} title={l.empty}>
                  <p>{l.emptyText}</p>
                  <div className="row">
                    {create}
                    {bringIn}
                  </div>
                </Empty>
              );
            }
            if (!items.length) {
              return (
                <Empty icon={SearchX} title={l.notFound}>
                  <p>{l.notFoundText}</p>
                  <Button onClick={() => change({ ...ANY, sort: filter.sort })}>{l.reset}</Button>
                </Empty>
              );
            }
            const first = trail.length * SIZE + 1;
            const known = trail.length > 0 || !cursor;
            return (
              <div className={css.list} data-old={products.isPlaceholderData || undefined}>
                <ProductTable items={items} chosen={chosen} onChoose={editable ? choose : undefined} />
                <nav className={css.pages} aria-label={t.products.title}>
                  <span className="soft nums">
                    {known ? l.shown(f.number(first), f.number(first + items.length - 1), total ?? "") : total}
                  </span>
                  <span className="row">
                    {cursor && (
                      <Button look="quiet" onClick={() => void navigate(addressOf(filter))}>
                        {l.first}
                      </Button>
                    )}
                    {trail.length > 0 && (
                      <Button
                        onClick={() =>
                          void navigate(addressOf(filter, trail.at(-1) || undefined), { state: { trail: trail.slice(0, -1) } })
                        }
                      >
                        {l.previous}
                      </Button>
                    )}
                    {next && (
                      <Button
                        onClick={() => void navigate(addressOf(filter, next), { state: { trail: [...trail, cursor ?? ""] } })}
                      >
                        {l.next}
                      </Button>
                    )}
                  </span>
                </nav>
              </div>
            );
          }}
        </Loaded>
      </Card>
      {chosen.size > 0 && page && (
        <BulkBar
          ids={[...chosen]}
          titles={new Map(page.items.map((p) => [p.id, p.title]))}
          total={chosen.size < page.total || page.total_is_partial ? total : undefined}
          onAll={() => all.start()}
          busy={all.busy}
          onChange={choose}
        />
      )}
      {exporting && total && (
        <ExportDialog
          conditions={wanted}
          count={page.total_is_partial ? total : t.catalog.productCount(page.total)}
          onClose={() => setExporting(false)}
        />
      )}
    </>
  );
}

/** Numbers that lead here count archived products too, and the list does not show them by itself. */
function Archived({ filter }: { filter: Filter }) {
  const { t } = useI18n();
  const archived = { ...filter, status: "archived" };
  const count = useQuery(productsQuery({ ...conditions(archived), limit: 1 })).data?.total ?? 0;
  if (!count) return null;
  return (
    <p className={css.archived}>
      {t.products.list.archived(count)} <Link to={addressOf(archived)}>{t.products.list.showArchived}</Link>
    </p>
  );
}
