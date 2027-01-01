import { useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { Chips, Combo } from "../../ui/Combo";
import { AreaField, FieldError, SelectField, TextField } from "../../ui/Field";
import { LangTabs } from "../../ui/LangTabs";
import { useReadOnly } from "../../ui/readOnly";
import { useKnown } from "../stores/known";
import type { Amounts as All } from "./draft";
import css from "./selling.module.css";
import { useShop } from "./shop";

type Texts = Record<string, string>;
interface Text {
  /** As the server calls it. */
  at: string;
  label: string;
  hint?: string;
  value: Texts;
  onChange: (value: Texts) => void;
  long?: boolean;
  max: number;
}
interface TextsProps {
  lang: string;
  onLang: (lang: string) => void;
  errors: FieldErrors;
  /** The first one is the name, and a language counts as filled if it has it. */
  all: [Text, ...Text[]];
}
/** Short texts for customers, in every language of the store. */
export function TextFields({ lang, onLang, errors, all }: TextsProps) {
  const { languages } = useShop();
  const main = languages[0] ?? lang;
  const [name] = all;
  return (
    <>
      <LangTabs
        languages={languages}
        value={lang}
        onChange={onLang}
        filled={(l) => !!name.value[l]?.trim()}
        wrong={(l) => all.some((x) => errors[`${x.at}.${l}`])}
      />
      {all.map((x) => {
        const Field = x.long ? AreaField : TextField;
        return (
          <Field
            key={x.at}
            label={x.label}
            hint={x.hint}
            optional={x !== name}
            required={x === name && lang === main}
            wide
            autoComplete="off"
            maxLength={x.max}
            placeholder={lang === main ? undefined : x.value[main]}
            value={x.value[lang] ?? ""}
            onChange={(v) => x.onChange({ ...x.value, [lang]: v })}
            error={errors[`${x.at}.${lang}`]}
          />
        );
      })}
    </>
  );
}
/** The language to open so that a mistake can be seen. */
export function languageOf(errors: FieldErrors, now: string): string {
  const wrong = Object.keys(errors).flatMap((k) => /^(?:label|note|instructions)\.([\w-]+)$/.exec(k)?.[1] ?? []);
  return wrong.includes(now) ? now : (wrong[0] ?? now);
}

/** A mistake that belongs to no single field. The focus goes to it, as it would go to a field. */
export function Mistake({ children }: { children: string | undefined }) {
  if (!children) return null;
  return (
    <div data-problem tabIndex={-1}>
      <FieldError>{children}</FieldError>
    </div>
  );
}

interface AmountsProps {
  /** As the server calls it. */
  at: string;
  label: string;
  value: All;
  onChange: (value: All, currency: string) => void;
  errors: FieldErrors;
  optional?: boolean;
  hint?: string;
}
/** An amount in every currency of the store, side by side. */
export function Amounts({ at, label, value, onChange, errors, optional, hint }: AmountsProps) {
  const { t } = useI18n();
  const { currencies } = useShop();
  return (
    <fieldset className="stack-s">
      <legend className="strong">
        {label}
        {optional && <span className={css.optional}>{t.common.optional}</span>}
      </legend>
      <div className={css.amounts}>
        {currencies.map((c, n) => (
          <TextField
            key={c}
            label={`${label}, ${c}`}
            hideLabel
            prefix={c}
            inputMode="decimal"
            autoComplete="off"
            value={value[c] ?? ""}
            onChange={(v) => onChange({ ...value, [c]: v }, c)}
            // "At least one of them" is a mistake of the whole group, and somebody has to show it.
            error={errors[`${at}.${c}`] ?? (n === 0 ? errors[at] : undefined)}
          />
        ))}
      </div>
      {hint && <p className="small soft">{hint}</p>}
    </fieldset>
  );
}

interface CountriesProps {
  label: string;
  hint?: string;
  value: string[];
  onChange: (value: string[]) => void;
  error?: string;
}
export function Countries({ label, hint, value, onChange, error }: CountriesProps) {
  const { t, f } = useI18n();
  const readOnly = useReadOnly();
  const { countries } = useKnown();
  return (
    <div className="stack-s">
      <Chips
        label={label}
        items={value.map((id) => ({ id, name: f.country(id) }))}
        onRemove={readOnly ? undefined : (id) => onChange(value.filter((c) => c !== id))}
      />
      {readOnly ? (
        <FieldError>{error}</FieldError>
      ) : (
        <Combo
          label={label}
          hideLabel
          placeholder={t.selling.tariff.addCountry}
          hint={hint}
          choices={countries.filter((c) => !value.includes(c.id))}
          value={null}
          onChange={(id) => id && onChange([...value, id])}
          error={error}
        />
      )}
    </div>
  );
}

/** Which tax is taken from a price of delivery. With one class there is nothing to choose. */
export function TaxClassField({ value, onChange, error }: { value: string; onChange: (id: string) => void; error?: string }) {
  const { t } = useI18n();
  const { classes } = useShop();
  if (classes.length < 2 && !error) return null;
  const known = classes.some((c) => c.id === value);
  return (
    <SelectField label={t.selling.taxClass} value={value} onChange={onChange} error={error}>
      {!known && <option value={value}>{t.common.choose}</option>}
      {classes.map((c) => (
        <option key={c.id} value={c.id}>
          {c.name}
        </option>
      ))}
    </SelectField>
  );
}
