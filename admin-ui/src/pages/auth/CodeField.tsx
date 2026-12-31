import { useI18n } from "../../i18n";
import { TextField } from "../../ui/Field";

/** Apps show the code as "123 456", and people type it the same way. */
export const cleanCode = (code: string) => (/^[\d\s]+$/.test(code) ? code.replace(/\s/g, "") : code.trim());

export function CodeField(p: { name: string; value: string; onChange: (v: string) => void; error?: string; required?: boolean }) {
  const { t } = useI18n();
  return <TextField {...p} label={t.auth.code} autoComplete="one-time-code" spellCheck={false} mono />;
}
