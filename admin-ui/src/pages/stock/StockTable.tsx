import { useState } from "react";
import type { StockRow } from "../../api/client.gen";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { Badge } from "../../ui/Bits";
import { Picture } from "../../ui/Picture";
import { type Column, RowButton, Table } from "../../ui/Table";
import { useCatalog } from "../catalog/Catalog";
import { StockDialog } from "./StockDialog";
import css from "./stock.module.css";

/** `inside`: on the page of the product itself, so its name would only repeat the title. */
export function StockTable({ items, inside }: { items: StockRow[]; inside?: boolean }) {
  const { t, f } = useI18n();
  const s = t.sales.stock;
  const { nameOf } = useCatalog();
  const editable = useCan()("stock.write");
  const [open, setOpen] = useState<string | null>(null);
  const number = (n: string) => f.typed(n);
  const made = (r: StockRow) => r.options.map(nameOf).join(", ");
  const nameOfRow = (r: StockRow) => [inside ? "" : r.title, made(r)].filter(Boolean).join(", ") || r.sku;
  const columns: Column<StockRow>[] = [
    {
      head: s.thing,
      cell: (r) => (
        <span className={css.thing}>
          <Picture id={r.media_id} />
          <span>
            {inside ? (
              <span className="strong">{nameOfRow(r)}</span>
            ) : (
              <Link className="strong" to={`/products/${r.product}`}>
                {r.title}
              </Link>
            )}
            {!inside && made(r) && <span className="soft"> {made(r)}</span>}
          </span>
        </span>
      ),
    },
    { head: s.sku, cell: (r) => r.sku },
    {
      head: s.onHand,
      end: true,
      cell: (r) => (r.on_hand == null ? <span className="soft">{s.uncounted}</span> : number(r.on_hand)),
    },
    { head: s.reserved, end: true, cell: (r) => (r.on_hand == null ? "" : number(r.reserved)) },
    {
      head: s.available,
      end: true,
      cell: (r) => {
        if (r.available == null) return "";
        const n = Number(r.available);
        return n > 0 ? number(r.available) : <Badge tone={n < 0 ? "bad" : "warn"}>{number(r.available)}</Badge>;
      },
    },
  ];
  if (editable) {
    columns.push({
      head: s.change,
      actions: true,
      cell: (r) => (
        <RowButton onClick={() => setOpen(r.variant)}>
          {s.change}
          <span className="sr-only">: {nameOfRow(r)}</span>
        </RowButton>
      ),
    });
  }
  const chosen = items.find((r) => r.variant === open);
  return (
    <>
      <Table label={s.title} rows={items} rowKey={(r) => r.variant} columns={columns} />
      {chosen && <StockDialog row={chosen} name={nameOfRow(chosen)} onClose={() => setOpen(null)} />}
    </>
  );
}
