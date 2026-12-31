import { createContext, type ReactNode, useContext, useEffect, useMemo, useState } from "react";
import type en from "./en";
import { type Format, format } from "./format";

/**
 * Texts are plain objects, and every language must have the shape of the English one. So a missing or misspelled text
 * does not compile, and there are no keys that could end up on the screen.
 */
export type Messages = typeof en;

const load = {
  uk: () => import("./uk"),
  en: () => import("./en"),
} satisfies Record<string, () => Promise<{ default: Messages }>>;
export type Lang = keyof typeof load;
/** Every language is named in itself: people look for a word they can read. */
export const languages: { id: Lang; name: string }[] = [
  { id: "uk", name: "Українська" },
  { id: "en", name: "English" },
];

const STORED = "rustcart.lang";
function preferred(): Lang {
  const known = (l: string | null | undefined) => languages.find((x) => x.id === l?.split("-")[0])?.id;
  return known(localStorage.getItem(STORED)) ?? navigator.languages.map(known).find(Boolean) ?? "en";
}

interface I18n {
  lang: Lang;
  t: Messages;
  f: Format;
  setLang(l: Lang): void;
}
const Context = createContext<I18n | null>(null);
interface Loaded {
  lang: Lang;
  t: Messages;
}

export async function loadLanguage(lang: Lang = preferred()): Promise<Loaded> {
  return { lang, t: (await load[lang]()).default };
}

export function I18nProvider({ initial, children }: { initial: Loaded; children: ReactNode }) {
  const [loaded, setLoaded] = useState(initial);
  useEffect(() => {
    document.documentElement.lang = loaded.lang;
  }, [loaded.lang]);
  const value = useMemo<I18n>(
    () => ({
      ...loaded,
      f: format(loaded.lang),
      setLang(l) {
        localStorage.setItem(STORED, l);
        void loadLanguage(l).then(setLoaded);
      },
    }),
    [loaded],
  );
  return <Context value={value}>{children}</Context>;
}

export function useI18n(): I18n {
  const c = useContext(Context);
  if (!c) throw new Error("no I18nProvider");
  return c;
}

/** A text of a module: in the current language if the author has translated it. */
export function localized(text: Record<string, string> | undefined, lang: Lang): string | undefined {
  return text?.[lang] ?? text?.en ?? Object.values(text ?? {})[0];
}
