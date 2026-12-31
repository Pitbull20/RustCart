import { useQuery } from "@tanstack/react-query";
import { Layers } from "lucide-react";
import { useMemo, useState } from "react";
import { optionsQuery } from "../../../api/queries";
import { useCan } from "../../../app/access";
import { useI18n } from "../../../i18n";
import type { FormOf } from "../../../lib/form";
import { useStable } from "../../../lib/stable";
import { Button } from "../../../ui/Button";
import { FieldError, SelectField } from "../../../ui/Field";
import { Card } from "../../../ui/Page";
import { useCatalog } from "../../catalog/Catalog";
import type { ProductDraft } from "../draft";
import { isPriced, type VariantDraft } from "./draft";
import { FillBar } from "./FillBar";
import { Generator } from "./Generator";
import { VariantDialog } from "./VariantDialog";
import { type EditVariant, VariantTable } from "./VariantTable";

interface Props {
  form: FormOf<ProductDraft>;
  editable: boolean;
}
/** The table of variants, or an offer to make them if the product is a simple one. */
export function VariantsCard({ form, editable }: Props) {
  const { t, f } = useI18n();
  const c = t.products.variantsCard;
  const pricing = useCan()("price.write");
  const { currencies, nameOf } = useCatalog();
  const known = useQuery(optionsQuery).data;
  const [currency, setCurrency] = useState(currencies[0]?.code ?? "");
  const [generating, setGenerating] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const { options, variants, media, kind } = form.values;
  const { update } = form;
  form.error("variants");
  form.error("options");
  form.zone("variants");

  const names = useMemo(
    () => new Map((known ?? []).flatMap((o) => o.values.map((v) => [v.id, nameOf(v.label)] as const))),
    [known, nameOf],
  );
  const name = (v: VariantDraft) => v.values.map((x) => names.get(x) ?? "…").join(" / ");
  const place = (key: string) => variants.findIndex((v) => v.key === key);
  const edit = useStable<Parameters<EditVariant>, void>((key, change, at) =>
    update("variants", (all) => all.map((v) => (v.key === key ? { ...v, ...change } : v)), `variants.${place(key)}.${at}`),
  );
  const opened = variants.find((v) => v.key === open);
  const codes = useMemo(() => [...new Set(variants.flatMap((v) => Object.keys(v.codes)))], [variants]);

  const generator = generating && (
    <Generator
      {...{ options, variants, pricing }}
      onClose={() => setGenerating(false)}
      onDone={(nextOptions, nextVariants) => {
        setGenerating(false);
        form.set("options", nextOptions);
        form.set("variants", nextVariants);
      }}
    />
  );
  if (!options.length) {
    // Splitting the only variant would mean giving its price to another one.
    if (!editable || (!pricing && variants.some(isPriced))) return null;
    return (
      <Card title={c.title} about={c.about}>
        <Button icon={Layers} onClick={() => setGenerating(true)}>
          {c.add}
        </Button>
        {generator}
      </Card>
    );
  }
  const own = (known ?? []).filter((o) => options.includes(o.id));
  return (
    <Card
      title={`${c.title} · ${f.number(variants.length)}`}
      actions={
        editable && (
          <Button icon={Layers} onClick={() => setGenerating(true)}>
            {c.edit}
          </Button>
        )
      }
    >
      <div className="stack">
        {currencies.length > 1 && (
          <SelectField label={c.prices} value={currency} onChange={setCurrency}>
            {currencies.map((x) => (
              <option key={x.code} value={x.code}>
                {x.code} — {f.currency(x.code)}
              </option>
            ))}
          </SelectField>
        )}
        {editable && (
          <FillBar
            key={currency}
            {...{ variants, currency, pricing }}
            options={own}
            onFill={(change) => update("variants", (all) => all.map(change))}
          />
        )}
        <FieldError>{form.errors.variants ?? form.errors.options}</FieldError>
        <VariantTable
          {...{ variants, currency, editable, pricing }}
          nameOf={name}
          errors={form.errors}
          onEdit={edit}
          onOpen={setOpen}
        />
      </div>
      {generator}
      {opened && (
        <VariantDialog
          name={name(opened)}
          variant={opened}
          {...{ media, codes, editable }}
          physical={kind === "physical"}
          edit={(change, at) => edit(opened.key, change, at)}
          errorOf={(field) => form.errors[`variants.${place(opened.key)}.${field}`]}
          onClose={() => setOpen(null)}
          fixed={variants.length < 2 ? c.removeLast : !pricing && isPriced(opened) ? c.removePriced : undefined}
          onRemove={() => {
            setOpen(null);
            update("variants", (all) => all.filter((v) => v.key !== opened.key));
          }}
        />
      )}
    </Card>
  );
}
