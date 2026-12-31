import type { ReactNode } from "react";
import { LanguageSelect } from "../../app/LanguageSelect";
import { useI18n } from "../../i18n";
import { NutIcon, Wordmark } from "../../ui/Bits";
import css from "./AuthLayout.module.css";

/** Everything that is shown before a person is let in. */
export function AuthLayout({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  return (
    <div className={css.layout}>
      <header className={css.plate}>
        <Wordmark />
        <p>{t.auth.tagline}</p>
        <NutIcon className={css.nut} />
      </header>
      <main className={css.side}>
        <LanguageSelect className={css.lang} />
        <div className={css.form}>{children}</div>
      </main>
    </div>
  );
}
