import { useSyncExternalStore } from "react";

/** The secret from `/admin/link#<token>`. Lives only in the memory of this tab. */
let token: string | null = null;
const listeners = new Set<() => void>();

export function takeToken() {
  if (!location.pathname.endsWith("/link") || location.hash.length < 2) return;
  token = location.hash.slice(1);
  history.replaceState(history.state, "", location.pathname);
  for (const l of listeners) l();
}
// Another link opened in the same tab changes only the part after `#`, so the page is not loaded again.
window.addEventListener("hashchange", takeToken);

export function useToken(): string | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => token,
  );
}
export function forgetToken() {
  token = null;
  for (const l of listeners) l();
}
