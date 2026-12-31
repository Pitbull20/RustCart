import { useCallback } from "react";
import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { SelectField, TextField } from "../../ui/Field";
import { LangTabs } from "../../ui/LangTabs";
import { Card } from "../../ui/Page";
import { useCatalog } from "../catalog/Catalog";
import { LabelField } from "../catalog/LabelField";
import { ValuesField } from "../catalog/ValuesField";
import type { ValueDraft } from "../catalog/values";
import type { OptionDraft } from "./draft";

const DISPLAYS = ["buttons", "select", "swatch", "image"];
interface Props {
  form: FormOf<OptionDraft>;
  lang: string;
  onLang: (lang: string) => void;
  editable: boolean;
}
export function OptionFields({ form, lang, onLang, editable }: Props) {
  const { t } = useI18n();
  const o = t.catalog.options;
  const { languages } = useCatalog();
  const { label, values, display } = form.values;
  form.zone("label");
  form.zone("values");
  form.error("values");
  const { update } = form;
  const updateValues = useCallback(
    (change: (all: ValueDraft[]) => ValueDraft[], at?: string) => update("values", change, at),
    [update],
  );
  const wrong = (l: string) => Object.keys(form.errors).some((k) => k.endsWith(`label.${l}`));
  return (
    <>
      <Card>
        <div className="stack">
          <LangTabs languages={languages} value={lang} onChange={onLang} filled={(l) => !!label[l]?.trim()} wrong={wrong} />
          <LabelField
            label={o.name}
            hint={o.nameHint}
            value={label}
            onChange={(v) => form.set("label", v)}
            lang={lang}
            errors={form.errors}
          />
          <SelectField label={o.display} hint={o.displayAbout[display]} {...form.field("display")}>
            {DISPLAYS.map((d) => (
              <option key={d} value={d}>
                {o.displays[d]}
              </option>
            ))}
          </SelectField>
          <TextField
            label={o.code}
            hint={o.codeHint}
            optional
            mono
            autoComplete="off"
            spellCheck={false}
            {...form.field("code")}
          />
        </div>
      </Card>
      <Card title={o.values} about={o.valuesAbout}>
        <div className="stack">
          {values.length > 0 && (
            <LangTabs
              languages={languages}
              value={lang}
              onChange={onLang}
              filled={(l) => values.every((v) => v.label[l]?.trim())}
              wrong={wrong}
            />
          )}
          <ValuesField
            label={o.values}
            name="values"
            value={values}
            update={updateValues}
            errors={form.errors}
            lang={lang}
            look={display === "swatch" || display === "image" ? display : undefined}
            disabled={!editable}
          />
        </div>
      </Card>
    </>
  );
}
