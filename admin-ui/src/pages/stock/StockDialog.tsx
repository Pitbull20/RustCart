import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import * as api from "../../api/client.gen";
import { ApiError } from "../../api/http";
import { movementsQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { places, plain } from "../../lib/decimal";
import { type FieldErrors, useForm } from "../../lib/form";
import { Ago } from "../../ui/Bits";
import { Dialog } from "../../ui/Dialog";
import { SelectField, TextField } from "../../ui/Field";
import { Form, Loaded } from "../../ui/Page";
import { Table } from "../../ui/Table";
import { toast } from "../../ui/Toasts";

interface Props {
  row: api.StockRow;
  name: string;
  onClose: () => void;
}
type Reason = "correction" | "receipt";

/** How many there are of one thing, and where the rest has gone. */
export function StockDialog({ row, name, onClose }: Props) {
  const { t, f } = useI18n();
  const s = t.sales.stock;
  const queries = useQueryClient();
  // The list under the dialog is read again now and then. What this person has seen is what they have begun with, or
  // what they have been told since then.
  const [seen, setSeen] = useState(row);
  const now = useRef(row);
  const shown = (n: string | null | undefined) => (n == null ? "" : f.typed(n));
  // Below zero it cannot be typed, but may already be there.
  const same = (typed: string) => seen.on_hand != null && typed === shown(seen.on_hand);
  const form = useForm({
    initial: {
      on_hand: shown(seen.on_hand),
      backorder: seen.backorder === "0" ? "" : shown(seen.backorder),
      reason: "correction" as Reason,
      note: "",
    },
    check(v) {
      const wrong: FieldErrors = {};
      for (const key of ["on_hand", "backorder"] as const) {
        if (key === "on_hand" && same(v.on_hand)) continue;
        const n = v[key].trim() ? plain(v[key]) : "0";
        if (n === null || places(n) > 3) wrong[key] = t.codes.errors.bad_number;
      }
      return wrong;
    },
    async submit(v, base) {
      const body = {
        on_hand: same(v.on_hand) ? seen.on_hand : v.on_hand.trim() ? plain(v.on_hand) : null,
        seen: seen.on_hand ?? null,
        // Somebody else may have changed it, and nobody would notice that it is written over.
        backorder: v.backorder === base.backorder ? undefined : (plain(v.backorder) ?? "0"),
        reason: v.reason,
        note: v.note,
      };
      try {
        return await api.setStock({ id: row.variant, body });
      } catch (e) {
        if (e instanceof ApiError && e.code === "stale") {
          const { items } = await api.listStock({ product: row.product, limit: 500 });
          now.current = items.find((r) => r.variant === row.variant) ?? now.current;
          setSeen(now.current);
          void queries.invalidateQueries({ queryKey: ["stock"] });
        }
        throw e;
      }
    },
    fieldOf: (e) => (e.code === "stale" ? "on_hand" : undefined),
    explain: (e) => (e.code === "stale" ? s.meanwhile(shown(now.current.on_hand) || s.uncounted) : undefined),
    done() {
      toast({ kind: "ok", text: s.saved });
      onClose();
    },
  });
  return (
    <Dialog title={s.changeOf(name)} onClose={onClose} wide>
      <div className="stack">
        <Form form={form} action={t.common.save}>
          <TextField label={s.number} hint={s.numberHint} inputMode="decimal" autoComplete="off" {...form.field("on_hand")} />
          {form.values.on_hand.trim() && (
            <>
              <TextField
                label={s.backorder}
                hint={s.backorderHint}
                inputMode="decimal"
                autoComplete="off"
                optional
                {...form.field("backorder")}
              />
              <SelectField label={s.reason} value={form.values.reason} onChange={(v) => form.set("reason", v as Reason)}>
                {(["correction", "receipt"] as const).map((id) => (
                  <option key={id} value={id}>
                    {s.reasons[id]}
                  </option>
                ))}
              </SelectField>
              <TextField label={s.note} optional autoComplete="off" wide {...form.field("note")} />
            </>
          )}
        </Form>
        <Journal variant={row.variant} />
      </div>
    </Dialog>
  );
}

function Journal({ variant }: { variant: string }) {
  const { t, f } = useI18n();
  const s = t.sales.stock;
  const all = useQuery({ ...movementsQuery(variant), staleTime: 0 });
  const why = (reason: string) => s.why[reason as keyof typeof s.why] ?? reason;
  const delta = (n: string) => (n.startsWith("-") ? `−${f.typed(n.slice(1))}` : `+${f.typed(n)}`);
  return (
    <section className="stack-s">
      <h3>{s.journal}</h3>
      <Loaded query={all}>
        {(list) =>
          list.length ? (
            <Table
              label={s.journal}
              rows={list.map((m, n) => ({ ...m, key: `${m.at}-${n}` }))}
              rowKey={(m) => m.key}
              columns={[
                { head: s.reason, cell: (m) => why(m.reason) },
                { head: s.delta, end: true, cell: (m) => delta(m.delta) },
                { head: s.note, cell: (m) => [m.staff, m.note].filter(Boolean).join(": ") },
                { head: s.at, cell: (m) => <Ago at={m.at} /> },
              ]}
            />
          ) : (
            <p className="soft">{s.journalEmpty}</p>
          )
        }
      </Loaded>
    </section>
  );
}
