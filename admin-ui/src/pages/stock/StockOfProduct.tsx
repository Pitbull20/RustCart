import { useQuery } from "@tanstack/react-query";
import { stockQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { FoldCard } from "../../ui/FoldCard";
import { Loaded } from "../../ui/Page";
import { StockTable } from "./StockTable";

/** Is saved apart from the product: things are sold while somebody writes the description. */
export function StockOfProduct({ id }: { id: string }) {
  const { t, f } = useI18n();
  const s = t.sales.stock;
  const allowed = useCan()("stock.read");
  const stock = useQuery({ ...stockQuery({ product: id, limit: 500 }), enabled: allowed });
  const items = stock.data?.items ?? [];
  // Services and files are not counted.
  if (!allowed || (stock.data && !items.length)) return null;
  const counted = items.filter((r) => r.available != null);
  const sum = counted.reduce((n, r) => n + Number(r.available), 0);
  return (
    <FoldCard
      title={s.onProduct}
      summary={counted.length ? `${s.available}: ${f.number(sum)}` : s.uncounted}
      start={counted.length > 0}
      wrong={false}
    >
      <Loaded query={stock}>{() => <StockTable items={items} inside />}</Loaded>
    </FoldCard>
  );
}
