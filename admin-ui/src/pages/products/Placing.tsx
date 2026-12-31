import { useQuery } from "@tanstack/react-query";
import { FolderTree, Star } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { brandsQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import type { FormOf } from "../../lib/form";
import { Button, IconButton } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { Chips, Combo } from "../../ui/Combo";
import { FieldError } from "../../ui/Field";
import { Card } from "../../ui/Page";
import { CategoryPicker } from "../catalog/CategoryPicker";
import { useCategories } from "../catalog/categories";
import type { ProductDraft } from "./draft";

interface Props {
  form: FormOf<ProductDraft>;
  editable: boolean;
}
/** Categories and the brand. */
export function Placing({ form, editable }: Props) {
  const { t } = useI18n();
  const p = t.products.page;
  const [picking, setPicking] = useState(false);
  const { categories } = useCategories();
  const { value, onChange, error } = form.field("categories");
  return (
    <Card title={p.placing}>
      <div className="stack">
        <div className="stack-s">
          <span className="strong">{p.categories}</span>
          {value.length ? (
            <Chips
              label={p.categories}
              items={value.flatMap((id) => categories?.choice(id) ?? [])}
              onRemove={editable ? (id) => onChange(value.filter((x) => x !== id)) : undefined}
            >
              {(c, n) => {
                if (value.length < 2) return null;
                if (n === 0) return <span className="small soft">{p.mainCategory}</span>;
                if (!editable) return null;
                return (
                  <IconButton
                    label={p.makeMain(c.name)}
                    icon={Star}
                    onClick={() => onChange([c.id, ...value.filter((x) => x !== c.id)])}
                  />
                );
              }}
            </Chips>
          ) : (
            <p className="small soft">{p.noCategories}</p>
          )}
          <FieldError>{error}</FieldError>
          {editable && (
            <div>
              <Button icon={FolderTree} onClick={() => setPicking(true)}>
                {p.pickCategories}
              </Button>
            </div>
          )}
        </div>
        <Brand form={form} editable={editable} />
      </div>
      {picking && (
        <CategoryPicker
          title={t.catalog.pickCategories}
          multiple
          chosen={value}
          onClose={() => setPicking(false)}
          onDone={(chosen) => {
            setPicking(false);
            onChange(chosen);
          }}
        />
      )}
    </Card>
  );
}

function Brand({ form, editable }: Props) {
  const { t } = useI18n();
  const p = t.products.page;
  const brands = useQuery(brandsQuery).data ?? [];
  const create = useAction(
    async (name: string) => (await api.createBrand({ body: { name } })).id,
    (id) => form.set("brand_id", id),
    { inline: true },
  );
  return (
    <>
      <Combo
        label={p.brand}
        optional
        choices={brands}
        value={form.values.brand_id}
        onChange={(id) => form.set("brand_id", id)}
        error={form.error("brand_id")}
        create={{ label: p.createBrand, run: create.run }}
        clearable
        disabled={!editable}
      />
      <Problem error={create.problem} />
    </>
  );
}
