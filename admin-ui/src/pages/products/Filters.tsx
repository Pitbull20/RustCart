import { useQuery } from "@tanstack/react-query";
import { ChevronDown, SlidersHorizontal } from "lucide-react";
import { useId, useState } from "react";
import { brandsQuery, storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Combo } from "../../ui/Combo";
import { SelectField } from "../../ui/Field";
import { SearchField } from "../../ui/SearchField";
import { CategoryPicker } from "../catalog/CategoryPicker";
import { useCategories } from "../catalog/categories";
import css from "./Filters.module.css";
import { ANY, countOf, type Filter, isInside, NONE, SORTS, type Sort } from "./filter";
import { Precise } from "./Precise";

const STATUSES = ["active", "draft", "archived"] as const;

export function Filters({ filter, onChange }: { filter: Filter; onChange: (f: Filter) => void }) {
  const { t, f } = useI18n();
  const l = t.products.list;
  const stores = useQuery({ ...storesQuery, enabled: useCan()("store.read") }).data ?? [];
  const brands = useQuery(brandsQuery).data ?? [];
  const [open, setOpen] = useState(false);
  const id = useId();
  const count = countOf(filter);
  const set = (change: Partial<Filter>) => onChange({ ...filter, ...change });
  return (
    <div className={css.filters}>
      <div className={css.first}>
        <SearchField label={l.find} value={filter.q} onChange={(q) => set({ q })} />
        <span className={css.more}>
          <Button icon={SlidersHorizontal} aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}>
            {l.filters}
            {count > 0 && ` · ${f.number(count)}`}
          </Button>
        </span>
      </div>
      <div id={id} className={css.rest} data-open={open || undefined}>
        <SelectField label={l.status} value={filter.status} onChange={(status) => set({ status })}>
          <option value="">{l.allStatuses}</option>
          {STATUSES.map((s) => (
            <option key={s} value={s}>
              {t.products.statuses[s]}
            </option>
          ))}
        </SelectField>
        <CategoryFilter
          value={filter.category}
          onChange={(category) => set({ category, direct: filter.direct && isInside({ ...filter, category }) })}
        />
        <Combo
          label={l.brand}
          placeholder={l.allBrands}
          choices={brands}
          value={filter.brand || null}
          onChange={(brand) => set({ brand: brand ?? "" })}
          clearable
        />
        {(stores.length > 1 || filter.store) && (
          <SelectField label={l.store} value={filter.store} onChange={(store) => set({ store })}>
            <option value="">{l.allStores}</option>
            {stores.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </SelectField>
        )}
        <SelectField label={l.sort} value={filter.sort} onChange={(sort) => set({ sort: sort as Sort })}>
          {SORTS.map((s) => (
            <option key={s} value={s}>
              {l.sorts[s]}
            </option>
          ))}
        </SelectField>
        {(count > 0 || filter.q) && (
          <Button look="quiet" onClick={() => onChange({ ...ANY, sort: filter.sort })}>
            {l.reset}
          </Button>
        )}
      </div>
      <Precise filter={filter} onChange={set} />
    </div>
  );
}

/** Looks like other lists around, but opens the tree. */
function CategoryFilter({ value, onChange }: { value: string; onChange: (category: string) => void }) {
  const { t } = useI18n();
  const l = t.products.list;
  const id = useId();
  const [open, setOpen] = useState(false);
  const { categories } = useCategories();
  const name = value === NONE ? l.noCategory : value ? (categories?.nameOf(value) ?? "") : l.allCategories;
  const pick = (category: string) => {
    setOpen(false);
    onChange(category);
  };
  return (
    <div className={css.field}>
      <span id={id} className="strong">
        {l.category}
      </span>
      <button
        type="button"
        id={`${id}-button`}
        className={css.opener}
        aria-labelledby={`${id} ${id}-button`}
        aria-haspopup="dialog"
        title={value && value !== NONE ? categories?.pathOf(value) : undefined}
        onClick={() => setOpen(true)}
      >
        <span>{name}</span>
        <ChevronDown size={16} aria-hidden="true" />
      </button>
      {open && (
        <CategoryPicker
          title={t.catalog.pickCategory}
          chosen={value && value !== NONE ? [value] : []}
          onClose={() => setOpen(false)}
          onDone={([category]) => pick(category ?? "")}
          extra={
            <div className="row">
              <Button onClick={() => pick("")}>{l.allCategories}</Button>
              <Button onClick={() => pick(NONE)}>{l.noCategory}</Button>
            </div>
          }
        />
      )}
    </div>
  );
}
