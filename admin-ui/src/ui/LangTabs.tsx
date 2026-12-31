import { useI18n } from "../i18n";
import css from "./LangTabs.module.css";

interface Props {
  languages: string[];
  value: string;
  onChange: (language: string) => void;
  /** Whether there is a text in the language already. */
  filled: (language: string) => boolean;
  /** Whether something is wrong in it. */
  wrong?: (language: string) => boolean;
}

/** Which language the texts below are in. With one language there is nothing to choose, so there is nothing to see. */
export function LangTabs({ languages, value, onChange, filled, wrong }: Props) {
  const { t, f } = useI18n();
  if (languages.length < 2) return null;
  return (
    <fieldset className={css.tabs}>
      <legend className="sr-only">{t.controls.textLanguage}</legend>
      {languages.map((l) => {
        const state = wrong?.(l) ? "wrong" : filled(l) ? "filled" : "empty";
        return (
          <button key={l} type="button" aria-pressed={l === value} onClick={() => onChange(l)}>
            <span className={css.dot} data-state={state} aria-hidden="true" />
            <span className={css.name}>{f.language(l)}</span>
            {state !== "filled" && (
              <span className="sr-only">, {state === "wrong" ? t.controls.hasMistake : t.controls.notFilled}</span>
            )}
          </button>
        );
      })}
    </fieldset>
  );
}
