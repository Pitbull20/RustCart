import { useI18n } from "../../i18n";
import { AreaField, TextField } from "../../ui/Field";

interface Texts {
  meta_title: string;
  meta_description: string;
}
interface Props<T extends Texts> {
  value: T;
  onChange: (field: keyof Texts, text: string) => void;
  errorOf: (field: keyof Texts) => string | undefined;
  /** What will be used if the fields are left empty. */
  instead: Texts;
}
/** How many characters search engines usually show. */
const GOOD = { meta_title: 60, meta_description: 160 };

export function SeoFields<T extends Texts>({ value, onChange, errorOf, instead }: Props<T>) {
  const { t } = useI18n();
  const wire = (field: keyof Texts) => ({
    value: value[field],
    onChange: (text: string) => onChange(field, text),
    error: errorOf(field),
    placeholder: instead[field],
    hint: value[field] ? t.catalog.length(value[field].length, GOOD[field]) : undefined,
    autoComplete: "off",
    wide: true,
  });
  return (
    <>
      <TextField label={t.catalog.metaTitle} {...wire("meta_title")} />
      <AreaField label={t.catalog.metaDescription} {...wire("meta_description")} />
    </>
  );
}
