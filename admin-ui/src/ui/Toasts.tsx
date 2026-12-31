import { CircleAlert, CircleCheck, X } from "lucide-react";
import { useEffect, useSyncExternalStore } from "react";
import { useI18n } from "../i18n";
import { describe } from "../lib/describe";
import { IconButton } from "./Button";
import css from "./Toasts.module.css";

type Toast = { kind: "ok"; text: string } | { kind: "error"; error: unknown };
type Shown = Toast & { id: number };
const SECONDS = 6;

let all: Shown[] = [];
let last = 0;
const listeners = new Set<() => void>();
function change(next: Shown[]) {
  all = next;
  for (const l of listeners) l();
}
const drop = (id: number) => change(all.filter((x) => x.id !== id));

/** A short note about what has just happened. Errors stay until they are dismissed: they need time to be read. */
export function toast(t: Toast) {
  last += 1;
  change([...all.slice(-2), { ...t, id: last }]);
}

export function Toasts() {
  const list = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => all,
  );
  return (
    // Always on the page: screen readers notice only what appears inside of a region they already know.
    <div className={css.region} aria-live="polite" aria-relevant="additions">
      {list.map((x) => (
        <One key={x.id} toast={x} />
      ))}
    </div>
  );
}
function One({ toast: x }: { toast: Shown }) {
  const { t } = useI18n();
  const ok = x.kind === "ok";
  useEffect(() => {
    if (!ok) return;
    const timer = setTimeout(() => drop(x.id), SECONDS * 1000);
    return () => clearTimeout(timer);
  }, [ok, x.id]);
  return (
    <div className={`${css.toast} ${css[x.kind]}`} role={ok ? undefined : "alert"}>
      {ok ? <CircleCheck size={18} aria-hidden="true" /> : <CircleAlert size={18} aria-hidden="true" />}
      <p>{ok ? x.text : describe(x.error, t)}</p>
      <IconButton label={t.common.dismiss} icon={X} onClick={() => drop(x.id)} />
    </div>
  );
}
