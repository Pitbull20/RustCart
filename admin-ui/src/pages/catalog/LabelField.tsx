import type { FieldErrors } from "../../lib/form";
import { TextField } from "../../ui/Field";
import { useCatalog } from "./Catalog";

interface Props {
  label: string;
  hint?: string;
  value: Record<string, string>;
  onChange: (value: Record<string, string>) => void;
  lang: string;
  errors: FieldErrors;
}
/** A short name in the language chosen above the field. */
export function LabelField({ label, hint, value, onChange, lang, errors }: Props) {
  const { main_language: main } = useCatalog();
  return (
    <TextField
      label={label}
      hint={hint}
      required={lang === main}
      autoComplete="off"
      placeholder={lang === main ? undefined : value[main]}
      value={value[lang] ?? ""}
      onChange={(v) => onChange({ ...value, [lang]: v })}
      error={errors[`label.${lang}`]}
    />
  );
}

/** A name at least in one language. */
export const checkLabels = (at: string, label: Record<string, string>, main: string, required: string): FieldErrors =>
  Object.values(label).some((v) => v.trim()) ? {} : { [`${at}.${main}`]: required };

/** Which language to open so that the mistake can be seen: the names of fields end with it. */
export function labelLanguage(fields: FieldErrors, now: string): string {
  const wrong = Object.keys(fields).flatMap((k) => /(?:^|\.)label\.([\w-]+)$/.exec(k)?.[1] ?? []);
  return !wrong.length || wrong.includes(now) ? now : (wrong[0] ?? now);
}
