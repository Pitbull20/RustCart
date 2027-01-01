import { useQuery } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { useState } from "react";
import type { Selection } from "../../api/client.gen";
import { brandsQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Chips, Combo } from "../../ui/Combo";
import { FieldError } from "../../ui/Field";
import { useReadOnly } from "../../ui/readOnly";
import { CategoryPicker } from "../catalog/CategoryPicker";
import { useCategories } from "../catalog/categories";
import { ProductPicker } from "../content/TargetField";
import { Things } from "../content/Things";

interface Props {
  value: Required<Selection>;
  onChange: (value: Required<Selection>) => void;
  error?: string;
}
/** Categories, brands and products: any of them will do. */
export function Goods({ value, onChange, error }: Props) {
  const { t } = useI18n();
  const p = t.sales.promotions;
  const readOnly = useReadOnly();
  const { categories } = useCategories();
  const brands = useQuery(brandsQuery).data ?? [];
  const [picking, setPicking] = useState<"category" | "product" | null>(null);
  const set = (change: Partial<Selection>) => onChange({ ...value, ...change });
  const without = (ids: string[], id: string) => ids.filter((x) => x !== id);
  const called = (id: string, name?: string) => ({ id, name: name ?? t.content.gone });
  return (
    <div className="stack">
      <div className="stack-s">
        <Chips
          label={p.categories}
          items={value.categories.map((id) => called(id, categories?.nameOf(id)))}
          onRemove={readOnly ? undefined : (id) => set({ categories: without(value.categories, id) })}
        />
        {!readOnly && (
          <div className="row">
            <Button icon={Plus} onClick={() => setPicking("category")}>
              {p.addCategory}
            </Button>
          </div>
        )}
      </div>
      <div className="stack-s">
        <Chips
          label={p.brands}
          items={value.brands.map((id) => called(id, brands.find((b) => b.id === id)?.name))}
          onRemove={readOnly ? undefined : (id) => set({ brands: without(value.brands, id) })}
        />
        {!readOnly && brands.length > 0 && (
          <Combo
            label={p.addBrand}
            optional
            choices={brands.filter((b) => !value.brands.includes(b.id))}
            value={null}
            onChange={(id) => id && set({ brands: [...value.brands, id] })}
          />
        )}
      </div>
      <Things
        kind="product"
        ids={value.products}
        onChange={(products) => set({ products })}
        onAdd={() => setPicking("product")}
      />
      <FieldError>{error}</FieldError>
      {picking === "category" && (
        <CategoryPicker
          title={p.addCategory}
          chosen={value.categories}
          multiple
          onClose={() => setPicking(null)}
          onDone={(chosen) => {
            setPicking(null);
            set({ categories: chosen });
          }}
        />
      )}
      {picking === "product" && (
        <ProductPicker
          without={value.products}
          onClose={() => setPicking(null)}
          onPick={(id) => {
            setPicking(null);
            set({ products: [...value.products, id] });
          }}
        />
      )}
    </div>
  );
}
