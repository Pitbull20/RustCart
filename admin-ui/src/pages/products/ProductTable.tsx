import type { ProductRow } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { Ago, Badge, type Tone } from "../../ui/Bits";
import { Picture } from "../../ui/Picture";
import { type Column, Table } from "../../ui/Table";
import { useCatalog } from "../catalog/Catalog";
import css from "./ProductTable.module.css";

const tones: Record<string, Tone> = { draft: "neutral", active: "good", archived: "warn" };
export function ProductStatus({ status }: { status: string }) {
  const { t } = useI18n();
  return <Badge tone={tones[status] ?? "neutral"}>{named(t.products.statuses, status)}</Badge>;
}

interface TableProps {
  items: ProductRow[];
  chosen: ReadonlySet<string>;
  onChoose?: (ids: Iterable<string>) => void;
}
export function ProductTable({ items, chosen, onChoose }: TableProps) {
  const { t } = useI18n();
  const l = t.products.list;
  const columns: Column<ProductRow>[] = [
    {
      head: l.product,
      cell: (p) => (
        <span className={css.product}>
          <Picture id={p.media_id} />
          <span>
            <Link to={`/products/${p.id}`} className="strong">
              {p.title}
            </Link>
            <span className="small soft">{p.variants > 1 ? t.products.variants(p.variants) : p.sku}</span>
          </span>
        </span>
      ),
    },
    { head: l.price, cell: (p) => <Price prices={p.prices} />, end: true },
    { head: l.status, cell: (p) => <ProductStatus status={p.status} /> },
    { head: l.brand, cell: (p) => p.brand ?? <span className="soft">—</span> },
    { head: l.updated, cell: (p) => <Ago at={p.updated_at} /> },
  ];
  const onChange = (ids: string[], on: boolean) => {
    const next = new Set(chosen);
    for (const id of ids) on ? next.add(id) : next.delete(id);
    onChoose?.(next);
  };
  return (
    <Table
      label={t.products.title}
      rows={items}
      rowKey={(p) => p.id}
      columns={columns}
      select={onChoose && { chosen, onChange, nameOf: (p) => l.select(p.title), label: l.selectPage }}
    />
  );
}

/** In the main currency, or in the first one that there is. */
function Price({ prices }: { prices: ProductRow["prices"] }) {
  const { t, f } = useI18n();
  const { currencies } = useCatalog();
  const currency = currencies.find((c) => prices[c.code])?.code;
  const range = currency && prices[currency];
  if (!range) return <span className="soft">{t.products.list.noPrice}</span>;
  return range.min === range.max ? f.money(range.min, currency) : f.moneyRange(range.min, range.max, currency);
}
