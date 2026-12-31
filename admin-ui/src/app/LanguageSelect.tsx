import { type Lang, languages, useI18n } from "../i18n";

export function LanguageSelect({ className }: { className?: string }) {
  const { t, lang, setLang } = useI18n();
  return (
    <select className={className} aria-label={t.shell.language} value={lang} onChange={(e) => setLang(e.target.value as Lang)}>
      {languages.map((l) => (
        <option key={l.id} value={l.id} lang={l.id}>
          {l.name}
        </option>
      ))}
    </select>
  );
}
