import type { StoreView } from "../../api/client.gen";

// Where pages of the storefront are, the way the server finds them.

/** Where the admin panel is open: all stores stand behind the same scheme and port. */
export type Here = Pick<Location, "protocol" | "port" | "origin">;

/** Ids grow with time, so this puts the oldest first. */
const byAge = (stores: StoreView[]) => [...stores].sort((a, b) => (a.id < b.id ? -1 : 1));

/** Stores without domains share the address of the admin panel, and the server shows only the oldest of them there. */
export const canOpen = (store: StoreView, stores: StoreView[]) =>
  store.domains.length > 0 || byAge(stores).find((s) => !s.domains.length)?.id === store.id;

/** What goes in front of an address: the main language of a store has nothing, others have their code. */
export const prefixOf = (main: string, language: string) => (language === main ? "/" : `/${language.toLowerCase()}/`);

/** `path` is without the slash in front; empty for the first page of the store. */
export function storeLink(store: StoreView, language: string, path: string, here: Here): string {
  const [domain] = store.domains;
  const origin = domain ? `${here.protocol}//${domain}${here.port && `:${here.port}`}` : here.origin;
  return origin + prefixOf(store.default_locale, language) + encodeURI(path);
}

/**
 * The page of a product or a category, in the oldest of the stores where it is: forms show addresses of that one.
 * The language is the wanted one if the store speaks it. A language without a text of its own has the address of the
 * main one.
 */
export function pageLink(
  page: { stores: string[]; addresses: Record<string, string> },
  stores: StoreView[],
  wanted: string,
  here: Here,
): string | null {
  const store = byAge(stores).find((s) => page.stores.includes(s.id) && canOpen(s, stores));
  if (!store) return null;
  const language = store.locales.includes(wanted) ? wanted : store.default_locale;
  const path = page.addresses[language] ?? page.addresses[store.default_locale] ?? Object.values(page.addresses)[0];
  return path ? storeLink(store, language, path, here) : null;
}

/** The prefix of an address in a form: as in the first store that has this language. */
export function prefixIn(ids: string[], stores: StoreView[], language: string, main: string): string {
  const store = byAge(stores).find((s) => ids.includes(s.id) && s.locales.includes(language));
  return prefixOf(store?.default_locale ?? main, language);
}
