import { useQuery } from "@tanstack/react-query";
import { attributesQuery, optionsQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { childrenOf } from "../../lib/tree";
import { Chips } from "../../ui/Combo";
import { CheckField } from "../../ui/Field";
import { useCatalog } from "../catalog/Catalog";
import { useCategories } from "../catalog/categories";
import { type Filter, isInside } from "./filter";

/** What is set by a link from another page. It is always in sight, also on a phone, where the rest is folded. */
export function Precise({ filter, onChange }: { filter: Filter; onChange: (change: Partial<Filter>) => void }) {
  const { t } = useI18n();
  const l = t.products.list;
  const { categories } = useCategories();
  const { uses, category, direct } = filter;
  const inside = categories && isInside(filter) && (direct || childrenOf(categories.tree, category).length > 0);
  if (!uses && !inside) return null;
  return (
    <div className="row">
      {uses && <Uses id={uses} onRemove={() => onChange({ uses: "" })} />}
      {inside && (
        <CheckField
          label={l.withInside(categories.nameOf(category))}
          value={!direct}
          onChange={(on) => onChange({ direct: !on })}
        />
      )}
    </div>
  );
}
function Uses({ id, onRemove }: { id: string; onRemove: () => void }) {
  const { t } = useI18n();
  const l = t.products.list;
  const { nameOf } = useCatalog();
  const options = useQuery(optionsQuery).data;
  const attributes = useQuery(attributesQuery).data;
  if (!options || !attributes) return null;
  const names = [
    ...options.flatMap((o) => [
      { id: o.id, name: l.usesOption(nameOf(o.label)) },
      ...o.values.map((v) => ({ id: v.id, name: l.usesValue(nameOf(o.label), nameOf(v.label)) })),
    ]),
    ...attributes.flatMap((a) => [
      { id: a.id, name: l.usesAttribute(nameOf(a.label)) },
      ...a.choices.map((c) => ({ id: c.id, name: l.usesValue(nameOf(a.label), nameOf(c.label)) })),
    ]),
  ];
  const name = names.find((x) => x.id === id)?.name ?? l.usesGone;
  return (
    <>
      <span>{l.uses}</span>
      <Chips label={l.uses} items={[{ id, name }]} onRemove={onRemove} />
    </>
  );
}
