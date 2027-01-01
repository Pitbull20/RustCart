import { useQuery } from "@tanstack/react-query";
import { ExternalLink, History, Plus, Puzzle, RotateCcw, Trash2, Upload } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { categoryQuery, layoutQuery, moduleBlocksQuery, pageQuery, productQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { Link, useLocation } from "../../lib/router";
import { uuid } from "../../lib/uuid";
import { Badge } from "../../ui/Bits";
import { Button, OutButton } from "../../ui/Button";
import { Callout, Problem } from "../../ui/Callout";
import { ask, Dialog } from "../../ui/Dialog";
import { FieldError } from "../../ui/Field";
import { LangTabs } from "../../ui/LangTabs";
import { Card, Form, Loaded } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { Sortable } from "../../ui/Sortable";
import { type Column, Table } from "../../ui/Table";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { useCatalog, useTextLanguage } from "../catalog/Catalog";
import { useStores } from "../catalog/StoresField";
import { canOpen, storeLink } from "../catalog/storeLink";
import { BlockCard, useBlockName } from "./BlockCard";
import { checkSlots, KINDS, languageOf, newBlock, readSlots, type Slots, wrongLanguage } from "./blocks";
import css from "./content.module.css";
import { checkModules, startOf } from "./moduleBlocks";
import { OfStore } from "./OfStore";
import { useTargetName } from "./targets";
import { Unread } from "./Unread";

const PAGES: api.PageKind[] = ["home", "category", "product", "page", "search"];

export default function BlockEditor({ params }: PageProps) {
  const { t } = useI18n();
  const b = t.content.blocks;
  const kind = PAGES.find((k) => k === params.kind) ?? "home";
  const entity = useLocation().query.get("entity");
  return (
    <OfStore title={entity ? b.one[kind] : b.kinds[kind]} back={{ to: "/blocks", label: b.title }}>
      {(store) => <Editor store={store} at={{ store: store.id, kind, entity }} />}
    </OfStore>
  );
}
type At = { store: string; kind: api.PageKind; entity: string | null };
function Editor({ store, at }: { store: api.StoreView; at: At }) {
  const layout = useQuery(layoutQuery(at));
  return <Loaded query={layout}>{(l) => <EditorForm {...{ store, at }} layout={l} />}</Loaded>;
}

function EditorForm({ store, at, layout }: { store: api.StoreView; at: At; layout: api.Layout }) {
  const { t, f } = useI18n();
  const b = t.content.blocks;
  const editable = useCan()("content.write");
  const { languages, main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const [history, setHistory] = useState(false);
  const offered = useQuery(moduleBlocksQuery(store.id)).data ?? [];
  const nameOf = useBlockName(offered);
  const { queryKey } = layoutQuery(at);
  const { form, base, stale } = useVersionedForm({
    view: layout,
    query: { queryKey, queryFn: ({ signal }) => api.getLayout(at, signal) },
    read: (l) => ({ slots: readSlots(l.slots, l.draft ?? l.published ?? l.standard) }),
    saved: b.draftSaved,
    check: (v) => ({ ...checkSlots(v.slots, t.codes.errors.required), ...checkModules(v.slots, offered, t, f.number) }),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    save: (_, version, all) => api.saveDraft({ ...at, body: { slots: all.slots, version } }),
  });
  form.zone("slots");
  const { slots } = form.values;
  const setSlot = (slot: string, change: (all: api.Block[]) => api.Block[], where = `slots.${slot}`) =>
    form.update("slots", (all: Slots) => ({ ...all, [slot]: change(all[slot] ?? []) }), where);

  const publish = useAction(async () => {
    await api.publishLayout({ ...at, body: { version: base.version } });
    toast({ kind: "ok", text: b.published });
  });
  const discard = useAction(async () => {
    if (!(await ask({ title: b.discardTitle, text: b.discardText, action: b.discard, danger: true }))) return;
    await api.saveDraft({ ...at, body: { slots: null, version: base.version } });
    form.restart(form.base);
    toast({ kind: "ok", text: b.discarded });
  });
  const filled = (l: string) =>
    Object.values(slots).some((all) => all.some((x) => x.content.kind === "text" && !!x.content.html[l]?.trim()));
  return (
    <ReadOnly value={!editable}>
      <Form
        form={form}
        action={b.saveDraft}
        page
        extra={
          <>
            {base.draft && (
              <Button icon={Upload} busy={publish.busy} idle={form.dirty} onClick={() => publish.start()}>
                {b.publish}
              </Button>
            )}
            <Preview {...{ store, at, lang }} signature={base.preview} idle={form.dirty} />
            {base.draft && (
              <Button look="quiet" icon={Trash2} busy={discard.busy} onClick={() => discard.start()}>
                {b.discard}
              </Button>
            )}
            {(base.revisions.length > 0 || base.live != null) && (
              <Button look="quiet" icon={History} onClick={() => setHistory(true)}>
                {b.history}
              </Button>
            )}
          </>
        }
      >
        {at.entity && <EntityName kind={at.kind} id={at.entity} />}
        {base.draft ? (
          <Callout tone="info" title={b.draftTitle}>
            <p>{b.draftText}</p>
          </Callout>
        ) : (
          <p className="soft">{base.live != null ? b.liveText : base.common ? b.commonText : b.standardText}</p>
        )}
        <Unread count={base.unread} />
        <LangTabs
          languages={languages}
          value={lang}
          onChange={setLang}
          filled={(l) => l === main || filled(l)}
          wrong={(l) => Object.keys(form.errors).some((k) => languageOf(k) === l)}
        />
        <FieldError>{form.errors.slots}</FieldError>
        {base.slots.map((slot) => (
          <Card key={slot} title={named(b.places, slot)} about={named(b.placesAbout, slot)}>
            <div className="stack">
              <FieldError>{form.errors[`slots.${slot}`]}</FieldError>
              {slots[slot]?.length ? (
                <Sortable
                  label={named(b.places, slot)}
                  items={slots[slot]}
                  keyOf={(x) => x.id}
                  nameOf={(x) => nameOf(x.content)}
                  onChange={(items) => setSlot(slot, () => items)}
                  className={css.blocks}
                  disabled={!editable}
                  row={({ item, index, handle }) => (
                    <BlockCard
                      {...{ handle, lang, offered }}
                      block={item}
                      locales={store.locales}
                      errors={form.errors}
                      at={`slots.${slot}.${index}`}
                      onChange={(next) =>
                        setSlot(slot, (all) => all.map((x) => (x.id === next.id ? next : x)), `slots.${slot}.${index}`)
                      }
                      onRemove={() => setSlot(slot, (all) => all.filter((x) => x.id !== item.id))}
                    />
                  )}
                />
              ) : (
                <p className="soft">{b.nothingHere}</p>
              )}
              {editable && (
                <fieldset className="row">
                  <legend className="sr-only">{b.add}</legend>
                  {KINDS.map((kind) => (
                    <Button key={kind} icon={Plus} onClick={() => setSlot(slot, (all) => [...all, newBlock(kind)])}>
                      {b.names[kind]}
                    </Button>
                  ))}
                  {offered.map((o) => {
                    const content = { kind: "module" as const, module: o.module, block: o.block, settings: startOf(o) };
                    return (
                      <Button
                        key={`${o.module}/${o.block}`}
                        icon={Puzzle}
                        onClick={() => setSlot(slot, (all) => [...all, { id: uuid(), content }])}
                      >
                        {nameOf(content)}
                      </Button>
                    );
                  })}
                </fieldset>
              )}
            </div>
          </Card>
        ))}
        <Problem error={publish.problem ?? discard.problem} />
        <StaleNotice stale={stale} title={b.stale} label={() => b.title} show={() => null} />
      </Form>
      {history && (
        <HistoryDialog
          {...{ at, layout: base }}
          edited={form.dirty}
          onShown={() => form.restart(form.base)}
          onClose={() => setHistory(false)}
        />
      )}
    </ReadOnly>
  );
}

/** Whose blocks these are, with a way to the thing itself. */
function EntityName({ kind, id }: { kind: api.PageKind; id: string }) {
  const { t } = useI18n();
  const thing = kind === "category" || kind === "product" || kind === "page" ? kind : "page";
  const name = useTargetName({ kind: thing, id });
  const to = { category: "/categories", product: "/products", page: "/pages" }[thing];
  return <p>{name === null ? t.content.gone : <Link to={`${to}/${id}`}>{name}</Link>}</p>;
}

interface PreviewProps {
  store: api.StoreView;
  at: At;
  lang: string;
  signature: string;
  idle: boolean;
}
/** To the page itself with a signature that lets anybody see the draft. */
function Preview({ store, at, lang, signature, idle }: PreviewProps) {
  const { t } = useI18n();
  const stores = useStores();
  const [kind, id] = [at.kind, at.entity ?? ""];
  const category = useQuery({ ...categoryQuery(id), enabled: kind === "category" && !!id });
  const product = useQuery({ ...productQuery(id), enabled: kind === "product" && !!id });
  const page = useQuery({ ...pageQuery(id), enabled: kind === "page" && !!id });
  const addresses = (category.data ?? product.data ?? page.data)?.addresses;
  const language = store.locales.includes(lang) ? lang : store.default_locale;
  const fixed = { home: "", search: "search" }[kind as string];
  const path = fixed ?? addresses?.[language] ?? addresses?.[store.default_locale];
  // Blocks of all categories are seen on any of them, and which one is for the owner to choose.
  if (path === undefined || !stores || !canOpen(store, stores)) return null;
  if (idle) return <span className="small soft">{t.content.blocks.saveToSee}</span>;
  return (
    <OutButton look="quiet" icon={ExternalLink} href={`${storeLink(store, language, path, location)}?draft=${signature}`}>
      {t.content.blocks.preview}
    </OutButton>
  );
}

interface HistoryProps {
  at: At;
  layout: api.Layout;
  /** There are changes that have not been saved even as a draft. */
  edited: boolean;
  onShown: () => void;
  onClose: () => void;
}
function HistoryDialog({ at, layout, edited, onShown, onClose }: HistoryProps) {
  const { t, f } = useI18n();
  const b = t.content.blocks;
  const editable = useCan()("content.write");
  const show = useAction(
    async (revision: number | null) => {
      if ((layout.draft || edited) && !(await ask({ title: b.discardTitle, text: b.revertDrops, action: b.show, danger: true })))
        return;
      await api.showRevision({ ...at, body: { revision, version: layout.version } });
      onShown();
      toast({ kind: "ok", text: b.reverted });
      onClose();
    },
    undefined,
    { inline: true },
  );
  const live = layout.live ?? null;
  const columns: Column<api.Revision | null>[] = [
    { head: b.revision, cell: (r) => (r ? f.dateTime(r.published_at) : layout.common ? b.common : b.standard) },
    { head: b.who, cell: (r) => r?.published_by ?? "" },
    {
      head: b.action,
      actions: true,
      cell: (r) =>
        (r?.number ?? null) === live ? (
          <Badge tone="good">{b.onShow}</Badge>
        ) : (
          editable && (
            <Button icon={RotateCcw} busy={show.busy} onClick={() => show.start(r?.number ?? null)}>
              {b.show}
            </Button>
          )
        ),
    },
  ];
  return (
    <Dialog title={b.history} onClose={onClose} wide>
      <Table label={b.history} rows={[...layout.revisions, null]} rowKey={(r) => String(r?.number ?? 0)} columns={columns} />
      <Problem error={show.problem} />
    </Dialog>
  );
}
