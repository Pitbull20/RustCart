import { type QueryKey, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { ApiError, Cancelled } from "../api/http";
import { useI18n } from "../i18n";
import { type FieldErrors, useForm } from "../lib/form";
import { catchUp, changed, same } from "../lib/same";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { toast } from "./Toasts";

interface Options<S extends { version: number }, V> {
  view: S;
  query: { queryKey: QueryKey; queryFn: (c: { signal: AbortSignal }) => Promise<S> };
  /** Puts what has just been read where `view` comes from, if that is not `queryKey` itself. */
  keep?: (next: S) => void;
  read: (view: S) => V;
  /** Gets only what the person has changed, and the version it was based on. */
  save: (edits: Partial<V>, version: number, all: V, from: S) => Promise<unknown>;
  /** What to say when it is done. */
  saved: string;
  /** My edits on top of what somebody else has saved. By default a field is taken whole. */
  merge?: (base: V, mine: V, theirs: V) => V;
  check?: (values: V, from: S) => FieldErrors;
  explain?: (e: ApiError) => string | undefined;
  failed?: (fields: FieldErrors) => void;
}

/**
 * A form over something that several people may edit at once. The server refuses to save over a newer version;
 * then the person sees what is different and decides, and what they have typed stays.
 */
export function useVersionedForm<S extends { version: number }, V extends object>(o: Options<S, V>) {
  const { view, query, read } = o;
  const queries = useQueryClient();
  const [base, setBase] = useState(view);
  const [theirs, setTheirs] = useState<S | null>(null);
  const fresh = async () => {
    const next = await query.queryFn({ signal: new AbortController().signal });
    if (o.keep) o.keep(next);
    else queries.setQueryData(query.queryKey, next);
    return next;
  };
  /** What is on the screen now, and what has been sent. */
  const latest = useRef<V | null>(null);
  const sent = useRef<V | null>(null);
  const form = useForm<V, S>({
    initial: read(base),
    check: o.check && ((values) => o.check?.(values, base) ?? {}),
    explain: o.explain,
    failed: o.failed,
    async submit(values, from) {
      sent.current = values;
      try {
        await o.save(changed(values, from), base.version, values, base);
      } catch (e) {
        if (!(e instanceof ApiError && e.code === "stale")) throw e;
        setTheirs(await fresh());
        throw new Cancelled();
      }
      return fresh();
    },
    done(next) {
      // On a slow connection a person goes on typing while it is being saved.
      const saved = read(next);
      const now = latest.current && sent.current ? catchUp(sent.current, latest.current, saved, o.merge) : saved;
      take(next, changed(now, saved));
      toast({ kind: "ok", text: o.saved });
    },
  });
  useEffect(() => {
    latest.current = form.values;
  }, [form.values]);
  function take(next: S, edits: Partial<V> = {}) {
    setBase(next);
    setTheirs(null);
    form.restart(read(next), edits);
  }
  // Someone has changed it, and there is nothing of ours to lose: simply show the new state.
  if (view.version !== base.version && !form.dirty && !form.busy && !theirs) take(view);

  const mine = () => (theirs && o.merge ? o.merge(form.base, form.values, read(theirs)) : changed(form.values, form.base));
  return {
    form,
    base,
    stale: theirs && {
      theirs: read(theirs),
      mine: form.base,
      keep: () => take(theirs, mine()),
      drop: () => take(theirs),
    },
  };
}

interface StaleProps<V> {
  stale: { theirs: V; mine: V; keep: () => void; drop: () => void } | null;
  title?: string;
  label: (field: keyof V & string) => string;
  /** `null` if the values are too large to be shown: then only the name of the field is. */
  show: (field: keyof V & string, value: unknown) => ReactNode;
}
export function StaleNotice<V extends object>({ stale, title, label, show }: StaleProps<V>) {
  const { t } = useI18n();
  const box = useRef<HTMLDivElement>(null);
  const visible = stale !== null;
  useEffect(() => {
    if (visible) box.current?.focus();
  }, [visible]);
  if (!stale) return null;
  const fields = (Object.keys(stale.theirs) as (keyof V & string)[]).filter((k) => !same(stale.theirs[k], stale.mine[k]));
  return (
    <div role="alert" tabIndex={-1} ref={box}>
      <Callout tone="warn" title={title ?? t.common.staleTitle}>
        <p>{t.common.staleText}</p>
        <ul>
          {fields.map((k) => {
            const [before, after] = [show(k, stale.mine[k]), show(k, stale.theirs[k])];
            return (
              <li key={k}>
                {label(k)}
                {after !== null && (
                  <>
                    : <s>{before}</s> → <strong>{after}</strong>
                  </>
                )}
              </li>
            );
          })}
        </ul>
        <div className="row">
          <Button onClick={stale.keep}>{t.common.staleKeep}</Button>
          <Button look="quiet" onClick={stale.drop}>
            {t.common.staleTake}
          </Button>
        </div>
      </Callout>
    </div>
  );
}
