import { useQuery } from "@tanstack/react-query";
import { X } from "lucide-react";
import type { Attribute, AttributeValue } from "../../api/client.gen";
import { attributesQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import type { FormOf } from "../../lib/form";
import { Link } from "../../lib/router";
import { IconButton } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { Chips, Combo } from "../../ui/Combo";
import { SelectField, TextField } from "../../ui/Field";
import { LangTabs } from "../../ui/LangTabs";
import { Card } from "../../ui/Page";
import { useCatalog } from "../catalog/Catalog";
import css from "./AttributeFields.module.css";
import type { ProductDraft } from "./draft";
import { useNewValues } from "./variants/newValues";

const EMPTY: Record<string, AttributeValue> = {
  text: { kind: "text", value: {} },
  number: { kind: "number", value: "" },
  bool: { kind: "bool", value: true },
  date: { kind: "date", value: "" },
  enum: { kind: "enum", value: [] },
};

interface Props {
  form: FormOf<ProductDraft>;
  lang: string;
  onLang: (lang: string) => void;
  editable: boolean;
}
/** What the product is described by. Those that it has are fields, the rest wait in the list below. */
export function AttributeFields({ form, lang, onLang, editable }: Props) {
  const { t } = useI18n();
  const a = t.products.attributes;
  const { nameOf, languages } = useCatalog();
  const known = useQuery(attributesQuery).data ?? [];
  const { attributes } = form.values;
  form.zone("attributes");
  const own = known.flatMap((x) => {
    const value = attributes[x.id];
    return value ? [{ x, value }] : [];
  });
  const free = known.filter((x) => !attributes[x.id]);
  const texts = own.flatMap(({ value }) => (value.kind === "text" ? [value.value] : []));
  if (!own.length && !editable) return null;
  const put = (id: string, value: AttributeValue) =>
    form.update("attributes", (all) => ({ ...all, [id]: value }), `attributes.${id}`);
  return (
    <Card title={a.title} about={a.about}>
      <div className="stack">
        {texts.length > 0 && (
          <LangTabs languages={languages} value={lang} onChange={onLang} filled={(l) => texts.every((x) => x[l]?.trim())} />
        )}
        {own.map(({ x, value }) => (
          <div key={x.id} className={css.line}>
            <Value
              attribute={x}
              value={value}
              onChange={(v) => put(x.id, v)}
              lang={lang}
              error={form.errors[`attributes.${x.id}`] ?? form.errors[`attributes.${x.id}.${lang}`]}
              editable={editable}
            />
            {editable && (
              <IconButton
                label={t.controls.remove(nameOf(x.label))}
                icon={X}
                onClick={() =>
                  form.set("attributes", Object.fromEntries(Object.entries(attributes).filter(([id]) => id !== x.id)))
                }
              />
            )}
          </div>
        ))}
        {editable &&
          (known.length ? (
            free.length > 0 && (
              <Combo
                label={a.add}
                choices={free.map((x) => ({ id: x.id, name: nameOf(x.label), hint: x.unit }))}
                value={null}
                onChange={(id) => {
                  const chosen = known.find((x) => x.id === id);
                  const empty = chosen && EMPTY[chosen.kind];
                  if (chosen && empty) put(chosen.id, empty);
                }}
              />
            )
          ) : (
            <p className="small soft">
              {a.none} <Link to="/attributes/new">{a.createFirst}</Link>
            </p>
          ))}
      </div>
    </Card>
  );
}

interface ValueProps {
  attribute: Attribute;
  value: AttributeValue;
  onChange: (v: AttributeValue) => void;
  lang: string;
  error?: string;
  editable: boolean;
}
function Value({ attribute: x, value: v, onChange, lang, error, editable }: ValueProps) {
  const { t } = useI18n();
  const { nameOf, main_language: main } = useCatalog();
  const name = nameOf(x.label);
  const common = { label: x.unit ? t.products.attributes.withUnit(name, x.unit) : name, error, autoComplete: "off" };
  switch (v.kind) {
    case "text":
      return (
        <TextField
          {...common}
          placeholder={lang === main ? undefined : v.value[main]}
          value={v.value[lang] ?? ""}
          onChange={(text) => onChange({ ...v, value: { ...v.value, [lang]: text } })}
        />
      );
    case "number":
      return <TextField {...common} inputMode="decimal" value={v.value} onChange={(value) => onChange({ ...v, value })} />;
    case "date":
      return <TextField {...common} type="date" value={v.value} onChange={(value) => onChange({ ...v, value })} />;
    case "bool":
      return (
        <SelectField {...common} value={String(v.value)} onChange={(on) => onChange({ ...v, value: on === "true" })}>
          <option value="true">{t.common.yes}</option>
          <option value="false">{t.common.no}</option>
        </SelectField>
      );
    case "enum":
      return (
        <Choices
          attribute={x}
          label={name}
          error={error}
          value={v.value}
          onChange={(value) => onChange({ ...v, value })}
          editable={editable}
        />
      );
  }
}

interface ChoicesProps {
  attribute: Attribute;
  label: string;
  error?: string;
  value: string[];
  onChange: (value: string[]) => void;
  editable: boolean;
}
function Choices({ attribute, label, error, value, onChange, editable }: ChoicesProps) {
  const { t } = useI18n();
  const { nameOf } = useCatalog();
  const make = useNewValues();
  const create = useAction(
    (name: string) => make.choice(attribute.id, name),
    (id) => onChange([...new Set([...value, id])]),
    { inline: true },
  );
  const choices = attribute.choices.map((c) => ({ id: c.id, name: nameOf(c.label) }));
  return (
    <div className="stack-s">
      <Combo
        label={label}
        error={error}
        placeholder={t.products.attributes.addValue}
        choices={choices.filter((c) => !value.includes(c.id))}
        value={null}
        onChange={(id) => id && onChange([...value, id])}
        create={{ label: t.products.attributes.createValue, run: create.run }}
        disabled={!editable}
      />
      <Chips
        label={label}
        items={value.flatMap((id) => choices.find((c) => c.id === id) ?? [])}
        onRemove={editable ? (id) => onChange(value.filter((x) => x !== id)) : undefined}
      />
      <Problem error={create.problem} />
    </div>
  );
}
