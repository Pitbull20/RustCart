import { useQuery } from "@tanstack/react-query";
import { SearchX, Warehouse } from "lucide-react";
import { useDeferredValue, useState } from "react";
import { type StockAsked, stockQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { SelectField, TextField } from "../../ui/Field";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { CatalogGate } from "../catalog/Catalog";
import { StockTable } from "./StockTable";
import css from "./stock.module.css";

const SIZE = 50;
type StockFilter = NonNullable<StockAsked["only"]>;
const FILTERS: StockFilter[] = ["all", "out", "few", "short", "uncounted"];

export default function StockPage() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.sales.stock.title}>
      <List />
    </CatalogGate>
  );
}
function List() {
  const { t, f } = useI18n();
  const s = t.sales.stock;
  const [text, setText] = useState("");
  const [only, setOnly] = useState<StockFilter>("all");
  const [page, setPage] = useState(1);
  const q = useDeferredValue(text.trim());
  const stock = useQuery(stockQuery({ q: q || undefined, only, page, limit: SIZE }));
  const plain = !q && only === "all";
  return (
    <>
      <PageHeader title={s.title} intro={s.intro} />
      <Card bare>
        <div className={css.tools}>
          <TextField
            label={s.find}
            type="search"
            autoComplete="off"
            wide
            value={text}
            onChange={(v) => {
              setText(v);
              setPage(1);
            }}
          />
          <SelectField
            label={s.only}
            value={only}
            onChange={(v) => {
              setOnly(v as StockFilter);
              setPage(1);
            }}
          >
            {FILTERS.map((id) => (
              <option key={id} value={id}>
                {s.filters[id]}
              </option>
            ))}
          </SelectField>
        </div>
        <Loaded query={stock}>
          {({ items, total }) =>
            items.length ? (
              <>
                <StockTable items={items} />
                {total > SIZE && (
                  <nav className={css.pages} aria-label={s.title}>
                    <span className="soft">
                      {f.number((page - 1) * SIZE + 1)}–{f.number((page - 1) * SIZE + items.length)} / {f.number(total)}
                    </span>
                    <span className="row">
                      <Button idle={page === 1} onClick={() => setPage(page - 1)}>
                        {t.products.list.previous}
                      </Button>
                      <Button idle={page * SIZE >= total} onClick={() => setPage(page + 1)}>
                        {t.products.list.next}
                      </Button>
                    </span>
                  </nav>
                )}
              </>
            ) : (
              <Empty icon={plain ? Warehouse : SearchX} title={plain ? s.empty : s.nothing}>
                <p>{plain ? s.emptyText : s.nothingText}</p>
              </Empty>
            )
          }
        </Loaded>
      </Card>
    </>
  );
}
