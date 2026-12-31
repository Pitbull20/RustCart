import { useState } from "react";
import type { OptionType } from "../../../api/client.gen";
import { useI18n } from "../../../i18n";
import { Button } from "../../../ui/Button";
import { SelectField, TextField } from "../../../ui/Field";
import { useCatalog } from "../../catalog/Catalog";
import { NO_PRICE, SIZES, type VariantDraft } from "./draft";
import css from "./FillBar.module.css";

const WHAT = ["amount", "compare_at", ...SIZES] as const;
type What = (typeof WHAT)[number];

interface Props {
  options: OptionType[];
  variants: VariantDraft[];
  currency: string;
  pricing: boolean;
  onFill: (change: (v: VariantDraft) => VariantDraft) => void;
}
/** One value for a whole column, or for all variants of one size or colour. */
export function FillBar({ options, variants, currency, pricing, onFill }: Props) {
  const { t } = useI18n();
  const [c, s] = [t.products.variantsCard, t.products.selling];
  const { nameOf } = useCatalog();
  const [what, setWhat] = useState<What>(pricing ? "amount" : "weight_g");
  const [value, setValue] = useState("");
  const [where, setWhere] = useState("");
  const [filled, setFilled] = useState(0);
  const names: Record<What, string> = {
    amount: s.priceIn(currency),
    compare_at: s.oldPriceIn(currency),
    weight_g: s.weight,
    length_mm: s.length,
    width_mm: s.width,
    height_mm: s.height,
  };
  const fill = () => {
    const fits = (v: VariantDraft) => !where || v.values.includes(where);
    onFill((v) => {
      if (!fits(v)) return v;
      if (what !== "amount" && what !== "compare_at") return { ...v, [what]: value };
      return { ...v, prices: { ...v.prices, [currency]: { ...NO_PRICE, ...v.prices[currency], [what]: value } } };
    });
    setFilled(variants.filter(fits).length);
  };
  const used = new Set(variants.flatMap((v) => v.values));
  const forget =
    <T,>(set: (v: T) => void) =>
    (v: T) => {
      set(v);
      setFilled(0);
    };
  return (
    <fieldset className={css.fill}>
      <legend className="strong">{c.fill}</legend>
      <SelectField label={c.fillWhat} value={what} onChange={forget((v: string) => setWhat(v as What))}>
        {WHAT.filter((w) => pricing || (w !== "amount" && w !== "compare_at")).map((w) => (
          <option key={w} value={w}>
            {names[w]}
          </option>
        ))}
      </SelectField>
      <TextField
        label={c.fillValue}
        inputMode="decimal"
        autoComplete="off"
        value={value}
        onChange={forget(setValue)}
        onEnter={fill}
      />
      <SelectField label={c.fillWhere} value={where} onChange={forget(setWhere)}>
        <option value="">{c.everywhere}</option>
        {options.map((o) => (
          <optgroup key={o.id} label={nameOf(o.label)}>
            {o.values
              .filter((v) => used.has(v.id))
              .map((v) => (
                <option key={v.id} value={v.id}>
                  {nameOf(v.label)}
                </option>
              ))}
          </optgroup>
        ))}
      </SelectField>
      <Button onClick={fill}>{c.fillAction}</Button>
      <p className="small soft" role="status">
        {filled ? c.filled(filled) : c.clearHint}
      </p>
    </fieldset>
  );
}
