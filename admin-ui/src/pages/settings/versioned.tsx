import { type QueryKey, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { SettingsView } from "../../api/client.gen";
import { ApiError, Cancelled } from "../../api/http";
import { useI18n } from "../../i18n";
import { type FieldErrors, useForm } from "../../lib/form";
import { changed, same } from "../../lib/same";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { toast } from "../../ui/Toasts";

interface Options<V> {
  view: SettingsView;
  query: { queryKey: QueryKey; queryFn: (c: { signal: AbortSignal }) => Promise<SettingsView> };
  read: (view: SettingsView) => V;
  /** Gets only what the person has changed, and the version it was based on. */
  save: (edits: Partial<V>, version: number, all: V, from: SettingsView) => Promise<unknown>;
  check?: (values: V, from: SettingsView) => FieldErrors;
  explain?: (e: ApiError) => string | undefined;
}

/**
 * A form over settings that several people may edit at once. The server refuses to save over a newer version;
 * then the person sees what is different and decides, and what they have typed stays.
 */
export function useVersionedForm<V extends object>({ view, query, read, save, check, explain }: Options<V>) {
  const { t } = useI18n();
  const queries = useQueryClient();
  const [base, setBase] = useState(view);
  const [theirs, setTheirs] = useState<SettingsView | null>(null);
  const fresh = async () => {
    const next = await query.queryFn({ signal: new AbortController().signal });
    queries.setQueryData(query.queryKey, next);
    return next;
  };
  const form = useForm<V, SettingsView>({
    initial: read(base),
    check: check && ((values) => check(values, base)),
    explain,
    async submit(values, from) {
      try {
        await save(changed(values, from), base.version, values, base);
      } catch (e) {
        if (!(e instanceof ApiError && e.code === "stale")) throw e;
        setTheirs(await fresh());
        throw new Cancelled();
      }
      return fresh();
    },
    done(next) {
      take(next);
      toast({ kind: "ok", text: t.system.settings.saved });
    },
  });
  function take(next: SettingsView, edits: Partial<V> = {}) {
    setBase(next);
    setTheirs(null);
    form.restart(read(next), edits);
  }
  // Someone has changed the settings, and there is nothing of ours to lose: simply show the new ones.
  if (view.version !== base.version && !form.dirty && !form.busy && !theirs) take(view);

  return {
    form,
    base,
    stale: theirs && {
      theirs: read(theirs),
      mine: form.base,
      keep: () => take(theirs, changed(form.values, form.base)),
      drop: () => take(theirs),
    },
  };
}

interface StaleProps<V> {
  stale: { theirs: V; mine: V; keep: () => void; drop: () => void } | null;
  label: (field: keyof V & string) => string;
  show: (field: keyof V & string, value: unknown) => ReactNode;
}
export function StaleNotice<V extends object>({ stale, label, show }: StaleProps<V>) {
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
      <Callout tone="warn" title={t.common.staleTitle}>
        <p>{t.common.staleText}</p>
        <ul>
          {fields.map((k) => (
            <li key={k}>
              {label(k)}: <s>{show(k, stale.mine[k])}</s> → <strong>{show(k, stale.theirs[k])}</strong>
            </li>
          ))}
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
