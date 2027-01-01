import { useQuery } from "@tanstack/react-query";
import { ExternalLink, History, Plus, RotateCcw, Trash2, Upload } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { storeThemeQuery, themeFileQuery, themeFilesQuery } from "../../api/queries";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { navigate, useLocation } from "../../lib/router";
import { Badge } from "../../ui/Bits";
import { Button, OutButton } from "../../ui/Button";
import { Callout, Problem } from "../../ui/Callout";
import { ask, Dialog, DialogActions } from "../../ui/Dialog";
import { AreaField, TextField } from "../../ui/Field";
import { Card, Form, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { useStores } from "../catalog/StoresField";
import { canOpen, storeLink } from "../catalog/storeLink";
import { lastStore } from "../content/OfStore";
import css from "./themes.module.css";

export default function ThemeFiles({ params }: PageProps) {
  const { t } = useI18n();
  const code = params.code ?? "";
  const files = useQuery(themeFilesQuery(code));
  return (
    <>
      <PageHeader title={t.themes.filesOf(code)} back={{ to: "/themes", label: t.themes.title }} intro={t.themes.filesIntro} />
      <Loaded query={files}>{(f) => <Editor code={code} theme={f} />}</Loaded>
    </>
  );
}

function Editor({ code, theme }: { code: string; theme: api.FilesOfTheme }) {
  const { t } = useI18n();
  const x = t.themes;
  const { path: page, query } = useLocation();
  const [find, setFind] = useState("");
  const [history, setHistory] = useState(false);
  const [adding, setAdding] = useState(false);
  const chosen = query.get("path");
  const open = (path: string) => void navigate(`${page}?path=${encodeURIComponent(path)}`, { replace: true });
  const wanted = find.trim().toLowerCase();
  const list = theme.files.filter((f) => f.path.toLowerCase().includes(wanted));

  const publish = useAction(
    async () => {
      if (!(await ask({ title: x.publishTitle, text: x.publishText(theme.stores.length), action: x.publish }))) return;
      await api.publishTheme({ code, body: { version: theme.version } });
      toast({ kind: "ok", text: x.published });
    },
    undefined,
    { inline: true },
  );
  const discard = useAction(async () => {
    if (!(await ask({ title: x.discardTitle, text: x.discardText, action: x.discard, danger: true }))) return;
    await api.revertTheme({ code, body: { revision: theme.live ?? null, version: theme.version } });
    toast({ kind: "ok", text: x.discarded });
  });
  return (
    <div className="stack">
      {theme.has_draft && (
        <Callout tone={theme.problem ? "bad" : "info"} title={theme.problem ? x.draftBroken : x.draftTitle}>
          {theme.problem ? <p className={css.problem}>{theme.problem}</p> : <p>{x.draftText}</p>}
          <div className="row">
            <Button icon={Upload} look="main" busy={publish.busy} idle={!!theme.problem} onClick={() => publish.start()}>
              {x.publish}
            </Button>
            <TryOn code={code} stores={theme.stores} />
            <Button look="quiet" icon={Trash2} busy={discard.busy} onClick={() => discard.start()}>
              {x.discard}
            </Button>
          </div>
          <Problem error={publish.problem} />
        </Callout>
      )}
      <div className={css.editor}>
        <Card>
          <div className="stack-s">
            <TextField label={x.findFile} type="search" autoComplete="off" value={find} onChange={setFind} />
            <nav aria-label={x.files}>
              <ul className={css.files}>
                {list.map((f) => (
                  <li key={f.path}>
                    <button
                      type="button"
                      disabled={!f.text}
                      aria-current={f.path === chosen || undefined}
                      onClick={() => open(f.path)}
                    >
                      <span>{f.path}</span>
                      {f.drafted ? (
                        <Badge tone="warn">{x.drafted}</Badge>
                      ) : f.changed ? (
                        <Badge tone="info">{x.changed}</Badge>
                      ) : (
                        f.from !== code && <span className="small soft">{f.from}</span>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            </nav>
            <div className="row">
              <Button icon={Plus} onClick={() => setAdding(true)}>
                {x.addFile}
              </Button>
              {theme.revisions.length > 0 && (
                <Button look="quiet" icon={History} onClick={() => setHistory(true)}>
                  {x.history}
                </Button>
              )}
            </div>
          </div>
        </Card>
        {chosen ? (
          <OneFile key={chosen} code={code} path={chosen} />
        ) : (
          <Card>
            <p className="soft">{x.chooseFile}</p>
          </Card>
        )}
      </div>
      {history && <HistoryDialog {...{ code, theme }} onClose={() => setHistory(false)} />}
      {adding && (
        <NewFile
          paths={theme.files.map((f) => f.path)}
          {...{ code }}
          version={theme.version}
          onClose={() => setAdding(false)}
          onDone={(path) => {
            setAdding(false);
            open(path);
          }}
        />
      )}
    </div>
  );
}

/** To a shop that wears this theme, with a signature that shows the draft. */
function TryOn({ code, stores: ids }: { code: string; stores: string[] }) {
  const { t } = useI18n();
  const stores = useStores();
  // The one that the person was looking at, then any that wears the theme, then any at all.
  const open = stores?.filter((s) => canOpen(s, stores)) ?? [];
  const store = open.find((s) => s.id === lastStore()) ?? open.find((s) => ids.includes(s.id)) ?? open[0];
  const theme = useQuery({ ...storeThemeQuery(store?.id ?? "", code), enabled: !!store });
  if (!store || !theme.data) return null;
  return (
    <OutButton
      look="quiet"
      icon={ExternalLink}
      href={`${storeLink(store, store.default_locale, "", location)}?theme=${theme.data.trial}`}
    >
      {t.themes.tryOn}
    </OutButton>
  );
}

function OneFile({ code, path }: { code: string; path: string }) {
  const file = useQuery(themeFileQuery(code, path));
  return <Loaded query={file}>{(f) => <FileForm {...{ code, path }} file={f} />}</Loaded>;
}
function FileForm({ code, path, file }: { code: string; path: string; file: api.FileText }) {
  const { t } = useI18n();
  const x = t.themes;
  const { queryKey } = themeFileQuery(code, path);
  const {
    form,
    base: { version },
    stale,
  } = useVersionedForm({
    view: file,
    query: { queryKey, queryFn: ({ signal }) => api.themeFile({ code, path }, signal) },
    read: (f) => ({ text: f.text }),
    saved: x.draftSaved,
    save: (_, version, { text }) => api.editTheme({ code, body: { changes: { [path]: text }, version } }),
  });
  const back = useAction(async () => {
    if (!(await ask({ title: x.originalTitle(path), text: x.originalText, action: x.original, danger: true }))) return;
    await api.editTheme({ code, body: { changes: { [path]: null }, version } });
    form.restart(form.base);
    toast({ kind: "ok", text: x.draftSaved });
  });
  return (
    <Card title={path} about={file.from === code ? undefined : x.inherited(file.from)}>
      <Form
        form={form}
        action={x.saveDraft}
        extra={
          file.original !== file.text && (
            <Button look="quiet" icon={RotateCcw} busy={back.busy} onClick={() => back.start()}>
              {file.original == null ? x.removeFile : x.original}
            </Button>
          )
        }
      >
        <div className={css.code}>
          <AreaField label={path} hideLabel mono wide spellCheck={false} {...form.field("text")} />
        </div>
        <StaleNotice stale={stale} title={x.stale} label={() => path} show={() => null} />
      </Form>
    </Card>
  );
}

function NewFile(p: { code: string; version: number; paths: string[]; onClose: () => void; onDone: (path: string) => void }) {
  const { t } = useI18n();
  const x = t.themes;
  const form = useForm({
    initial: { path: "" },
    required: ["path"],
    async submit({ path }) {
      const name = path.trim();
      // One that is already there is opened, not emptied.
      if (!p.paths.includes(name)) await api.editTheme({ code: p.code, body: { changes: { [name]: "\n" }, version: p.version } });
      return name;
    },
    fieldOf: () => "path",
    done: p.onDone,
  });
  return (
    <Dialog title={x.addFile} onClose={p.onClose}>
      <Form form={form} action={x.addFile} always extra={<Button onClick={p.onClose}>{t.common.cancel}</Button>}>
        <TextField label={x.path} hint={x.pathHint} mono autoComplete="off" spellCheck={false} wide {...form.field("path")} />
      </Form>
    </Dialog>
  );
}

function HistoryDialog({ code, theme, onClose }: { code: string; theme: api.FilesOfTheme; onClose: () => void }) {
  const { t, f } = useI18n();
  const x = t.themes;
  const show = useAction(
    async (revision: number | null) => {
      if (theme.has_draft && !(await ask({ title: x.discardTitle, text: x.revertDrops, action: x.show, danger: true }))) return;
      await api.revertTheme({ code, body: { revision, version: theme.version } });
      toast({ kind: "ok", text: x.reverted });
      onClose();
    },
    undefined,
    { inline: true },
  );
  const columns: Column<api.ThemeRevision | null>[] = [
    { head: x.revision, cell: (r) => (r ? f.dateTime(r.published_at) : x.folder) },
    { head: x.who, cell: (r) => r?.published_by ?? "" },
    { head: x.changedFiles, cell: (r) => <span className="small">{r?.files.join(", ")}</span> },
    {
      head: x.action,
      actions: true,
      cell: (r) =>
        (r?.number ?? null) === (theme.live ?? null) ? (
          <Badge tone="good">{x.onShow}</Badge>
        ) : (
          <Button icon={RotateCcw} busy={show.busy} onClick={() => show.start(r?.number ?? null)}>
            {x.show}
          </Button>
        ),
    },
  ];
  return (
    <Dialog title={x.history} onClose={onClose} wide>
      <Table label={x.history} rows={[...theme.revisions, null]} rowKey={(r) => String(r?.number ?? 0)} columns={columns} />
      <Problem error={show.problem} />
      <DialogActions>
        <Button onClick={onClose}>{t.common.close}</Button>
      </DialogActions>
    </Dialog>
  );
}
