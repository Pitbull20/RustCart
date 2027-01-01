import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Plus, RotateCcw, X } from "lucide-react";
import { useCallback, useState } from "react";
import * as api from "../../api/client.gen";
import { menusQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { same } from "../../lib/same";
import { uuid } from "../../lib/uuid";
import { Button, IconButton } from "../../ui/Button";
import { ask, Dialog, DialogActions } from "../../ui/Dialog";
import { FieldError, TextField } from "../../ui/Field";
import { Card, Form, Loaded } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { Sortable } from "../../ui/Sortable";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { useCatalog } from "../catalog/Catalog";
import css from "./content.module.css";
import { editLine, type LineDraft, linesOf, placeOf, readLines } from "./menu";
import { OfStore } from "./OfStore";
import { TargetField } from "./TargetField";
import { type Target, useTargetName } from "./targets";
import { Unread } from "./Unread";

const LEVELS = 3;

export default function MenuPage() {
  const { t } = useI18n();
  return (
    <OfStore title={t.content.menus.title} intro={t.content.menus.intro}>
      {(store) => <Menus store={store.id} />}
    </OfStore>
  );
}
function Menus({ store }: { store: string }) {
  const menus = useQuery(menusQuery(store));
  return (
    <Loaded query={menus}>
      {({ slots, menus, standard }) => (
        <div className="stack">
          {slots.map((slot) => (
            <MenuForm key={slot} {...{ store, slot, standard }} saved={menus.find((m) => m.slot === slot)} />
          ))}
        </div>
      )}
    </Loaded>
  );
}

function MenuForm(p: { store: string; slot: string; saved?: api.MenuView; standard: api.MenuLine[] }) {
  const { t } = useI18n();
  const m = t.content.menus;
  const { store, slot, standard } = p;
  const editable = useCan()("content.write");
  const queries = useQueryClient();
  const { queryKey } = menusQuery(store);
  const viewOf = (saved?: api.MenuView) => saved ?? { slot, items: standard, version: 0, unread: 0 };
  const [open, setOpen] = useState<{ key: string | null; inside: string | null } | null>(null);
  const { form, base, stale } = useVersionedForm({
    view: viewOf(p.saved),
    query: {
      queryKey,
      async queryFn({ signal }) {
        const all = await api.listMenus({ store }, signal);
        queries.setQueryData(queryKey, all);
        return viewOf(all.menus.find((x) => x.slot === slot));
      },
    },
    // It is already where it comes from, together with the other menus.
    keep: () => {},
    read: (view) => ({ items: readLines(view.items) }),
    saved: m.saved,
    hold: open !== null,
    save: (_, version, { items }) => api.saveMenu({ store, slot, body: { items: linesOf(items), version } }),
  });
  form.zone("items");
  const { items } = form.values;
  const update = form.update;
  const setAll = useCallback((next: LineDraft[]) => update("items", () => next), [update]);
  const reset = useAction(async () => {
    if (!(await ask({ title: m.resetTitle, text: m.resetText, action: m.reset, danger: true }))) return;
    await api.saveMenu({ store, slot, body: { items: null, version: base.version } });
    form.restart(form.base);
    toast({ kind: "ok", text: m.saved });
  });
  const save = (line: LineDraft) => {
    update("items", (all) => {
      if (open?.key) return editLine(all, open.key, () => line);
      return open?.inside ? editLine(all, open.inside, (x) => ({ ...x, children: [...x.children, line] })) : [...all, line];
    });
    setOpen(null);
  };
  let edited: LineDraft | undefined;
  if (open?.key) editLine(items, open.key, (x) => (edited = x));
  return (
    <ReadOnly value={!editable}>
      <Card title={named(m.slots, slot)} about={named(m.slotsAbout, slot)}>
        <Form
          form={form}
          action={t.common.save}
          extra={
            base.version > 0 && (
              <Button look="quiet" icon={RotateCcw} busy={reset.busy} onClick={() => reset.start()}>
                {m.reset}
              </Button>
            )
          }
        >
          <Unread count={base.unread} />
          <FieldError>{form.errors.items}</FieldError>
          <Lines
            {...{ items, editable }}
            all={items}
            level={1}
            errors={form.errors}
            onOrder={setAll}
            onEdit={(key) => setOpen({ key, inside: null })}
            onAdd={(inside) => setOpen({ key: null, inside })}
            onRemove={(key) => update("items", (all) => editLine(all, key, () => null))}
            onInside={(key, children) => update("items", (all) => editLine(all, key, (x) => ({ ...x, children })))}
          />
          {!items.length && <p className="soft">{m.empty}</p>}
          {editable && (
            <div className="row">
              <Button icon={Plus} onClick={() => setOpen({ key: null, inside: null })}>
                {m.add}
              </Button>
            </div>
          )}
          <StaleNotice stale={stale} title={m.stale} label={() => named(m.slots, slot)} show={() => null} />
        </Form>
      </Card>
      {open && <LineDialog line={edited} onSave={save} onClose={() => setOpen(null)} />}
    </ReadOnly>
  );
}

interface LinesProps {
  items: LineDraft[];
  all: LineDraft[];
  level: number;
  editable: boolean;
  errors: Record<string, string>;
  onOrder: (items: LineDraft[]) => void;
  onInside: (key: string, children: LineDraft[]) => void;
  onEdit: (key: string) => void;
  onAdd: (inside: string) => void;
  onRemove: (key: string) => void;
}
function Lines(p: LinesProps) {
  const { t } = useI18n();
  const { items, editable, level } = p;
  if (!items.length) return null;
  return (
    <Sortable
      label={t.content.menus.lines}
      items={items}
      keyOf={(x) => x.key}
      nameOf={(x, n) => Object.values(x.label)[0] || t.content.menus.line(n + 1)}
      onChange={p.onOrder}
      className={css.lines}
      disabled={!editable}
      row={({ item, handle }) => {
        const at = placeOf(p.all, item.key) ?? "";
        const mistake = Object.entries(p.errors).find(([k]) => k.startsWith(`${at}.`) && !k.startsWith(`${at}.children`));
        return (
          <>
            <div className={css.line} data-wrong={mistake ? true : undefined}>
              {handle}
              <LineName line={item} />
              {editable && (
                <>
                  <Button look="quiet" onClick={() => p.onEdit(item.key)}>
                    {t.content.change}
                  </Button>
                  {level < LEVELS && item.target.kind !== "categories" && (
                    <IconButton label={t.content.menus.addInside} icon={Plus} onClick={() => p.onAdd(item.key)} />
                  )}
                  <IconButton label={t.common.delete} icon={X} onClick={() => p.onRemove(item.key)} />
                </>
              )}
            </div>
            <FieldError>{mistake?.[1]}</FieldError>
            <Lines {...p} items={item.children} level={level + 1} onOrder={(children) => p.onInside(item.key, children)} />
          </>
        );
      }}
    />
  );
}
function LineName({ line }: { line: LineDraft }) {
  const { t } = useI18n();
  const { nameOf } = useCatalog();
  const own = nameOf(line.label);
  const name = useTargetName(line.target);
  const kind = t.content.targets[line.target.kind];
  return (
    <span className={css.said}>
      <span className={own || name ? "strong" : "soft"}>{own || (name === null ? t.content.gone : name)}</span>{" "}
      <span className="small soft">{own && name && name !== kind ? `${kind}: ${name}` : name === kind ? "" : kind}</span>
    </span>
  );
}

function LineDialog({ line, onSave, onClose }: { line?: LineDraft; onSave: (line: LineDraft) => void; onClose: () => void }) {
  const { t, f } = useI18n();
  const m = t.content.menus;
  const { languages } = useCatalog();
  const [target, setTarget] = useState<Target>(line?.target ?? { kind: "category", id: "" });
  const [label, setLabel] = useState(line?.label ?? {});
  const nameless = target.kind === "url" || target.kind === "heading";
  const ready =
    !("id" in target && !target.id) &&
    !(target.kind === "url" && !target.url.trim()) &&
    (!nameless || Object.values(label).some((v) => v.trim()));
  const save = () => {
    const words = Object.fromEntries(Object.entries(label).filter(([, v]) => v.trim()));
    const next = { key: line?.key ?? uuid(), label: words, target, children: line?.children ?? [] };
    if (!line || !same(line, next)) onSave(next);
    else onClose();
  };
  return (
    <Dialog title={line ? m.edit : m.add} onClose={onClose}>
      <div className="stack">
        <TargetField
          kinds={["category", "page", "product", "url", "home", "categories", "heading"]}
          value={target}
          onChange={(next) => next && setTarget(next)}
          errors={{}}
          at="target"
        />
        {languages.map((l) => (
          <TextField
            key={l}
            label={languages.length > 1 ? `${m.label}: ${f.language(l)}` : m.label}
            hint={l === languages[0] && !nameless ? m.labelHint : undefined}
            autoComplete="off"
            wide
            value={label[l] ?? ""}
            onChange={(v) => setLabel({ ...label, [l]: v })}
          />
        ))}
      </div>
      <DialogActions>
        <Button onClick={onClose}>{t.common.cancel}</Button>
        <Button look="main" idle={!ready} onClick={save}>
          {t.common.done}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
