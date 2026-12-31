import { useQuery } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import * as api from "../../api/client.gen";
import { pageQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { navigate } from "../../lib/router";
import { merge } from "../../lib/same";
import { Badge } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { ask } from "../../ui/Dialog";
import { Form, Loaded, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { OpenInStore } from "../catalog/OpenInStore";
import { checkTexts, wrongLanguage } from "../catalog/texts";
import { BlocksLink } from "./BlocksLink";
import { changesOf, readPage, titlesIn } from "./draft";
import { PageFields } from "./PageFields";

export default function PageEdit({ params }: PageProps) {
  const { t } = useI18n();
  const page = useQuery(pageQuery(params.id ?? ""));
  return (
    <CatalogGate title={t.content.pages.title}>
      <Loaded query={page}>{(p) => <PageForm page={p} />}</Loaded>
    </CatalogGate>
  );
}

function PageForm({ page }: { page: api.ContentPage }) {
  const { t } = useI18n();
  const p = t.content.pages;
  const { id } = page;
  const editable = useCan()("content.write");
  const { languages, main_language: main, nameOf } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const { queryKey } = pageQuery(id);
  const { form, base, stale } = useVersionedForm({
    view: page,
    query: { queryKey, queryFn: ({ signal }) => api.getPage({ id }, signal) },
    read: (x) => readPage(x, languages),
    saved: p.saved,
    merge,
    check: (v) => checkTexts(v.translations, "title", main, t.codes.errors.required),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    save: (edits, version, _, from) =>
      api.updatePage({ id, body: { version, changes: changesOf(edits, readPage(from, languages)) } }),
  });
  const name = nameOf(titlesIn(base.translations));
  const remove = useAction(async () => {
    if (!(await ask({ title: p.deleteTitle(name), text: p.deleteText, action: t.common.delete, danger: true }))) return;
    await api.deletePage({ id });
    toast({ kind: "ok", text: p.deleted });
    await navigate("/pages", { force: true });
  });
  const show = (field: string, v: unknown) =>
    field === "status" ? named({ published: p.published, draft: p.draft }, String(v)) : null;
  return (
    <>
      <PageHeader title={name} back={{ to: "/pages", label: p.title }}>
        {base.status === "draft" && <Badge tone="neutral">{p.draft}</Badge>}
        {/* A draft can be opened too: the shop shows it to those who work here. */}
        <OpenInStore stores={base.stores} addresses={base.addresses} language={lang} />
        <BlocksLink kind="page" id={id} />
        <HistoryLink kind="page" id={id} />
        {editable && (
          <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
            {t.common.delete}
          </Button>
        )}
      </PageHeader>
      <ReadOnly value={!editable}>
        <Form form={form} action={t.common.save} page>
          <PageFields {...{ form, lang, editable }} onLang={setLang} />
          <StaleNotice stale={stale} title={p.stale} label={(k) => named(t.codes.fields, k)} show={show} />
        </Form>
      </ReadOnly>
    </>
  );
}
