import { type AnchorHTMLAttributes, type MouseEvent, useEffect, useRef, useSyncExternalStore } from "react";

// A small router of our own: besides matching paths we need to stop a person from losing unsaved changes, both on
// links and on the browser's Back button, and small routers do not do that.

const BASE = "/admin";
const listeners = new Set<() => void>();
const unsaved = new Set<() => boolean>();
let askToLeave: () => Promise<boolean> = async () => true;
/** Position in the history, kept in every entry. Tells how far back to go when a step has to be undone. */
let index: number = history.state?.index ?? 0;
let leaving = false;

const current = () => (location.pathname.slice(BASE.length) || "/") + location.search;
const emit = () => {
  for (const l of listeners) l();
};
const hasUnsaved = () => !leaving && [...unsaved].some((f) => f());

export function setAskToLeave(ask: typeof askToLeave) {
  askToLeave = ask;
}

interface How {
  replace?: boolean;
  force?: boolean;
  /** Do not scroll to the top: only a part of the page is going to change. */
  stay?: boolean;
  /** Something to keep with the address that is of no use to anybody whom it is sent to. */
  state?: object;
}
/**
 * Resolves to `false` if the person has decided to stay because of unsaved changes. With `force` nobody is asked:
 * for when they have just agreed to it, or there is nothing to save any more.
 */
export async function navigate(
  to: string,
  { replace = false, force = false, stay = false, state = {} }: How = {},
): Promise<boolean> {
  if (!force && hasUnsaved() && !(await askToLeave())) return false;
  if (!replace) index += 1;
  history[replace ? "replaceState" : "pushState"]({ ...state, index }, "", BASE + to);
  emit();
  if (!stay) window.scrollTo(0, 0);
  return true;
}
/** What `navigate` has kept with the present address. It survives a reload and going back, unlike a variable. */
export const kept = <T extends object>(): Partial<T> => history.state ?? {};

window.addEventListener("popstate", async (e: PopStateEvent) => {
  const target: number | undefined = e.state?.index;
  if (target === undefined) {
    // The address was edited by hand; the entry is new to us.
    index += 1;
    history.replaceState({ index }, "");
    return emit();
  }
  const steps = target - index;
  if (steps === 0) return;
  if (hasUnsaved()) {
    // The browser has already moved. Go back to where we were, then ask.
    history.go(-steps);
    if (!(await askToLeave())) return;
    leaving = true;
    history.go(steps);
    return;
  }
  leaving = false;
  index = target;
  emit();
});
window.addEventListener("beforeunload", (e) => {
  if (hasUnsaved()) e.preventDefault();
});

/** While `isUnsaved` answers `true`, leaving the page needs a confirmation. */
export function useUnsaved(isUnsaved: () => boolean) {
  const latest = useRef(isUnsaved);
  useEffect(() => {
    latest.current = isUnsaved;
  });
  useEffect(() => {
    const f = () => latest.current();
    unsaved.add(f);
    return () => {
      unsaved.delete(f);
    };
  }, []);
}

export function useLocation(): { path: string; query: URLSearchParams } {
  const at = useSyncExternalStore((l) => {
    listeners.add(l);
    return () => listeners.delete(l);
  }, current);
  const [path = "/", search] = at.split("?");
  return { path, query: new URLSearchParams(search) };
}

export type Params = Record<string, string>;
/** `/staff/:id` against `/staff/42` gives `{ id: "42" }`; `null` means it is another page. */
export function match(pattern: string, path: string): Params | null {
  const [want, have] = [pattern, path].map((p) => p.split("/").filter(Boolean)) as [string[], string[]];
  if (want.length !== have.length) return null;
  const params: Params = {};
  for (const [i, w] of want.entries()) {
    const h = have[i] ?? "";
    if (w.startsWith(":")) {
      try {
        params[w.slice(1)] = decodeURIComponent(h);
      } catch {
        return null;
      }
    } else if (w !== h) return null;
  }
  return params;
}

export function Link({ to, onClick, ...rest }: { to: string } & Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "href">) {
  const go = (e: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(e);
    // Everything else — a new tab, a download — is the browser's business.
    if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || rest.target) return;
    e.preventDefault();
    void navigate(to);
  };
  return <a href={BASE + to} onClick={go} {...rest} />;
}
