import { useCallback } from "react";
import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { CheckField, SelectField, TextField } from "../../ui/Field";
import { LangTabs } from "../../ui/LangTabs";
import { Card } from "../../ui/Page";
import { useCatalog } from "../catalog/Catalog";
import { LabelField } from "../catalog/LabelField";
import { ValuesField } from "../catalog/ValuesField";
import type { ValueDraft } from "../catalog/values";
import { type AttributeDraft, KINDS } from "./draft";

interface Props {
  form: FormOf<AttributeDraft>;
  lang: string;
  onLang: (lang: string) => void;
  editable: boolean;
  fresh?: boolean;
}
export function AttributeFields({ form, lang, onLang, editable, fresh }: Props) {
  const { t } = useI18n();
  const a = t.catalog.attributes;
  const { languages } = useCatalog();
  const { label, choices, kind } = form.values;
  form.zone("label");
  form.zone("choices");
  form.error("choices");
  const { update } = form;
  const updateChoices = useCallback(
    (change: (all: ValueDraft[]) => ValueDraft[], at?: string) => update("choices", change, at),
    [update],
  );
  const wrong = (l: string) => Object.keys(form.errors).some((k) => k.endsWith(`label.${l}`));
  return (
    <>
      <Card>
        <div className="stack">
          <LangTabs languages={languages} value={lang} onChange={onLang} filled={(l) => !!label[l]?.trim()} wrong={wrong} />
          <LabelField
            label={a.name}
            hint={a.nameHint}
            value={label}
            onChange={(v) => form.set("label", v)}
            lang={lang}
            errors={form.errors}
          />
          {fresh ? (
            <SelectField label={a.kind} hint={`${a.kindAbout[kind]} ${a.kindHint}`} {...form.field("kind")}>
              {KINDS.map((k) => (
                <option key={k} value={k}>
                  {a.kinds[k]}
                </option>
              ))}
            </SelectField>
          ) : (
            <p>
              <span className="soft">{a.kind}:</span> {a.kinds[kind] ?? kind}
            </p>
          )}
          {kind === "number" && (
            <TextField label={a.unit} hint={a.unitHint} optional autoComplete="off" {...form.field("unit")} />
          )}
          {/* Texts are all different, so there would be nothing to choose from. */}
          {["number", "bool", "enum"].includes(kind) && <CheckField label={a.filterable} {...form.field("filterable")} />}
          <CheckField label={a.comparable} {...form.field("comparable")} />
        </div>
      </Card>
      {kind === "enum" && (
        <Card title={a.choices} about={a.choicesAbout}>
          <div className="stack">
            {choices.length > 0 && (
              <LangTabs
                languages={languages}
                value={lang}
                onChange={onLang}
                filled={(l) => choices.every((v) => v.label[l]?.trim())}
                wrong={wrong}
              />
            )}
            <ValuesField
              label={a.choices}
              name="choices"
              value={choices}
              update={updateChoices}
              errors={form.errors}
              lang={lang}
              disabled={!editable}
            />
          </div>
        </Card>
      )}
    </>
  );
}
