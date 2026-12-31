import { useQueries } from "@tanstack/react-query";
import { productQuery } from "../../../api/queries";
import { useI18n } from "../../../i18n";
import { changeBy, compare, isTooCoarse } from "../../../lib/decimal";
import type { FormOf } from "../../../lib/form";
import { CheckField, SelectField, TextField } from "../../../ui/Field";
import { useCatalog } from "../../catalog/Catalog";
import { namesIn } from "../../catalog/texts";
import { type BulkDraft, checkBulk, signed } from "./actions";
import css from "./Bulk.module.css";

const EXAMPLES = 3;
/** From the smallest coin up. */
export const stepsOf = (exponent: number): string[] => [
  ...(exponent > 0 ? [`0.${"1".padStart(exponent, "0")}`, "0.5"] : []),
  "1",
  "5",
  "10",
  "50",
  "100",
];

export function PriceFields({ form, ids }: { form: FormOf<BulkDraft>; ids: string[] }) {
  const { t, f } = useI18n();
  const p = t.products.prices;
  const { currencies } = useCatalog();
  const { direction, currency } = form.values;
  const exponent = currencies.find((c) => c.code === currency)?.exponent ?? 2;
  return (
    <>
      <div className={css.formula}>
        <SelectField
          label={p.direction}
          {...form.field("direction")}
          onChange={(v) => form.set("direction", v === "dearer" ? v : "cheaper")}
        >
          <option value="cheaper">{p.cheaper}</option>
          <option value="dearer">{p.dearer}</option>
        </SelectField>
        <TextField label={p.by} inputMode="decimal" autoComplete="off" {...form.field("percent")} />
        {currencies.length > 1 && (
          <SelectField label={p.currency} {...form.field("currency")}>
            {currencies.map((c) => (
              <option key={c.code} value={c.code}>
                {c.code} — {f.currency(c.code)}
              </option>
            ))}
          </SelectField>
        )}
        <SelectField label={p.round} {...form.field("step")}>
          {stepsOf(exponent).map((s) => (
            <option key={s} value={s}>
              {p.roundTo(f.money(s, currency))}
            </option>
          ))}
        </SelectField>
      </div>
      {direction === "cheaper" && <CheckField label={p.crossOut} {...form.field("crossOut")} />}
      <Examples draft={form.values} ids={ids.slice(0, EXAMPLES)} />
    </>
  );
}

/** What is going to happen to the first of the selected products. */
function Examples({ draft, ids }: { draft: BulkDraft; ids: string[] }) {
  const { t, f } = useI18n();
  const p = t.products.prices;
  const { nameOf } = useCatalog();
  const products = useQueries({ queries: ids.map(productQuery) }).flatMap((q) => q.data ?? []);
  const percent = signed(draft);
  if (products.length < ids.length) return null;
  const examples = products.flatMap((x) => {
    const amounts = x.variants.flatMap((v) => v.prices[draft.currency]?.amount ?? []).sort(compare);
    return amounts.length ? [{ id: x.id, name: nameOf(namesIn(x.translations)), amounts }] : [];
  });
  if (!examples.length) return <p className="small soft">{p.noPrices}</p>;
  if (!percent || checkBulk(draft, t).percent) return null;
  /** From the lowest to the highest: the order does not change with the prices. */
  const show = (amounts: string[]) => {
    const [min = "0", max = min] = [amounts[0], amounts.at(-1)];
    return min === max ? f.money(min, draft.currency) : f.moneyRange(min, max, draft.currency);
  };
  return (
    <div className={css.examples}>
      <p className="strong">{p.example}</p>
      <ul>
        {examples.map(({ id, name, amounts }) => {
          const next = amounts.map((n) => changeBy(n, percent, draft.step));
          // One variant that cannot be rounded stops the whole product.
          const coarse = amounts.some((n, at) => isTooCoarse(n, next[at] ?? n, percent));
          return (
            <li key={id}>
              {p.exampleOf(name)}{" "}
              {coarse ? (
                <>
                  {show(amounts)} {p.tooCoarse}
                </>
              ) : (
                <>
                  <s className="soft">{show(amounts)}</s> → <strong className="nums">{show(next)}</strong>
                </>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
