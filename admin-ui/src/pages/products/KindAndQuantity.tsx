import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { SelectField, TextField } from "../../ui/Field";
import { FoldCard } from "../../ui/FoldCard";
import { useCatalog } from "../catalog/Catalog";
import { isUsual, type ProductDraft } from "./draft";
import css from "./KindAndQuantity.module.css";

const KINDS = ["physical", "digital", "service"];
const FIELDS = ["kind", "min_qty", "max_qty", "qty_step", "tax_class_id"] as const;

/** Most products are things that are sold by the piece, so all of this is folded until something differs. */
export function KindAndQuantity({ form }: { form: FormOf<ProductDraft> }) {
  const { t } = useI18n();
  const p = t.products.page;
  const catalog = useCatalog();
  const { kind, min_qty, max_qty, qty_step } = form.values;
  const summary = [
    p.kinds[kind] ?? kind,
    p.quantityFrom(min_qty),
    max_qty.trim() && p.quantityTo(max_qty),
    qty_step.trim() !== "1" && p.quantityStep(qty_step),
  ];
  const number = { inputMode: "decimal", autoComplete: "off" } as const;
  return (
    <FoldCard
      title={p.kindAndQuantity}
      summary={summary.filter(Boolean).join(" · ")}
      start={!isUsual(form.values, catalog)}
      wrong={FIELDS.some((f) => form.errors[f] !== undefined)}
    >
      <div className="stack">
        <SelectField label={p.kind} {...form.field("kind")}>
          {KINDS.map((k) => (
            <option key={k} value={k}>
              {p.kinds[k]}
            </option>
          ))}
        </SelectField>
        <div className={css.quantity}>
          <TextField label={p.minQty} {...number} {...form.field("min_qty")} />
          <TextField label={p.maxQty} {...number} {...form.field("max_qty")} />
        </div>
        <TextField label={p.qtyStep} hint={p.qtyStepHint} {...number} {...form.field("qty_step")} />
        {catalog.tax_classes.length > 1 && (
          <SelectField label={p.tax} {...form.field("tax_class_id")}>
            {catalog.tax_classes.map((x) => (
              <option key={x.id} value={x.id}>
                {x.name}
              </option>
            ))}
          </SelectField>
        )}
      </div>
    </FoldCard>
  );
}
