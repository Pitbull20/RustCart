import { useQuery } from "@tanstack/react-query";
import { createContext, type ReactNode, useContext, useMemo } from "react";
import type { StoreView, TaxClass } from "../../api/client.gen";
import { catalogQuery, taxesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { nameIn } from "../../lib/describe";
import type { Rules } from "./draft";
import type { Around } from "./summary";

/** What all forms on the page need to know about the store. The main language and the main currency go first. */
export interface Shop {
  store: StoreView;
  currencies: string[];
  languages: string[];
  /** The standard one goes first. Empty if this person may not see them. */
  classes: TaxClass[];
  nameOf: (label: Record<string, string>) => string;
  rules: Rules;
  around: Around;
}
const Context = createContext<Shop | null>(null);
export function useShop(): Shop {
  const c = useContext(Context);
  if (!c) throw new Error("no ShopGate");
  return c;
}

export function ShopGate({ store, children }: { store: StoreView; children: ReactNode }) {
  const { t, f } = useI18n();
  const can = useCan();
  const meta = useQuery({ ...catalogQuery, enabled: can("catalog.read") }).data?.tax_classes;
  const taxes = useQuery({ ...taxesQuery, enabled: !can("catalog.read") && can("setting.read") }).data?.classes;
  const classes = meta ?? taxes;
  const value = useMemo<Shop>(() => {
    const first = (main: string, all: string[]) => [...new Set([main, ...all])];
    const currencies = first(store.default_currency, store.currencies);
    const s = t.selling;
    return {
      store,
      currencies,
      languages: first(store.default_locale, store.locales),
      classes: classes ?? [],
      nameOf: (label) => nameIn(label, store.default_locale),
      rules: { currencies, language: store.default_locale, country: f.country, words: { ...t.codes.errors, ...s.mistakes } },
      around: { currency: store.default_currency, f, words: s.summary },
    };
  }, [store, classes, t, f]);
  return <Context value={value}>{children}</Context>;
}
