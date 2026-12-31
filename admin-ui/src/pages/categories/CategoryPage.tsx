import { useQuery } from "@tanstack/react-query";
import { Package, Trash2 } from "lucide-react";
import * as api from "../../api/client.gen";
import { categoryQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { navigate } from "../../lib/router";
import { merge } from "../../lib/same";
import { pathOf } from "../../lib/tree";
import { Badge } from "../../ui/Bits";
import { Button, LinkButton } from "../../ui/Button";
import { ask } from "../../ui/Dialog";
import { Form, Loaded, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { useCategories } from "../catalog/categories";
import { OpenInStore } from "../catalog/OpenInStore";
import { checkNames, namesIn, wrongLanguage } from "../catalog/texts";
import { BlocksLink } from "../content/BlocksLink";
import { CategoryFields } from "./CategoryFields";
import { changesOf, readCategory } from "./draft";

export default function CategoryPage({ params }: PageProps) {
  const { t } = useI18n();
  const id = params.id ?? "";
  const category = useQuery(categoryQuery(id));
  return (
    <CatalogGate title={t.catalog.categories.title}>
      <Loaded query={category}>{(c) => <CategoryForm category={c} />}</Loaded>
    </CatalogGate>
  );
}

function CategoryForm({ category }: { category: api.Category }) {
  const { t } = useI18n();
  const c = t.catalog.categories;
  const { id } = category;
  const editable = useCan()("catalog.write");
  const { languages, main_language: main, nameOf } = useCatalog();
  const { categories } = useCategories();
  const [lang, setLang] = useTextLanguage();
  const { queryKey } = categoryQuery(id);
  const { form, base, stale } = useVersionedForm({
    view: category,
    query: { queryKey, queryFn: ({ signal }) => api.getCategory({ id }, signal) },
    read: (x) => readCategory(x, languages),
    saved: c.saved,
    merge,
    check: (v) => checkNames(v.translations, main, t.codes.errors.required),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    save: (edits, version, _, from) =>
      api.updateCategory({ id, body: { version, changes: changesOf(edits, readCategory(from, languages)) } }),
  });
  const name = nameOf(namesIn(base.translations));
  const remove = useAction(async () => {
    const products = categories?.tree.items.get(id)?.products ?? 0;
    const question = { title: c.deleteTitle(name), text: c.deleteText(products), action: t.common.delete, danger: true };
    if (!(await ask(question))) return;
    await api.deleteCategory({ id });
    toast({ kind: "ok", text: c.deleted });
    await navigate("/categories", { force: true });
  });
  // A category is on show only together with everything above it.
  const chain = categories ? pathOf(categories.tree, id) : [];
  const onShow = chain.length ? base.stores.filter((s) => chain.every((x) => x.status === "active" && x.stores.includes(s))) : [];
  const show = (field: string, v: unknown) =>
    field === "status" ? named({ active: c.shown, hidden: t.catalog.hidden }, String(v)) : null;
  return (
    <>
      <PageHeader title={name} back={{ to: "/categories", label: c.title }}>
        {base.status === "hidden" && <Badge tone="neutral">{t.catalog.hidden}</Badge>}
        <OpenInStore stores={onShow} addresses={base.addresses} language={lang} />
        <LinkButton look="quiet" icon={Package} to={`/products?category=${id}`}>
          {c.showProducts}
        </LinkButton>
        <BlocksLink kind="category" id={id} />
        <HistoryLink kind="category" id={id} />
        {editable && (
          <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
            {t.common.delete}
          </Button>
        )}
      </PageHeader>
      <ReadOnly value={!editable}>
        <Form form={form} action={t.common.save} page>
          <CategoryFields
            {...{ form, lang, editable }}
            onLang={setLang}
            place={category.parent_id ? (categories?.pathOf(category.parent_id) ?? "") : c.top}
          />
          <StaleNotice stale={stale} title={c.stale} label={(k) => named(t.codes.fields, k)} show={show} />
        </Form>
      </ReadOnly>
    </>
  );
}
