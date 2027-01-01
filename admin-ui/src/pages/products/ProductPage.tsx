import { useQuery } from "@tanstack/react-query";
import { Copy, Trash2 } from "lucide-react";
import * as api from "../../api/client.gen";
import { productQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { navigate } from "../../lib/router";
import { Button } from "../../ui/Button";
import { ask } from "../../ui/Dialog";
import { Form, Loaded, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { OpenInStore } from "../catalog/OpenInStore";
import { namesIn, wrongLanguage } from "../catalog/texts";
import { BlocksLink } from "../content/BlocksLink";
import { StockOfProduct } from "../stock/StockOfProduct";
import { checkProduct } from "./check";
import { changesOf, mergeProducts, readProduct } from "./draft";
import { ProductFields } from "./ProductFields";
import { ProductStatus } from "./ProductTable";

export default function ProductPage({ params }: PageProps) {
  const { t } = useI18n();
  const product = useQuery(productQuery(params.id ?? ""));
  return (
    <CatalogGate title={t.products.title}>
      <Loaded query={product}>{(p) => <ProductForm product={p} />}</Loaded>
    </CatalogGate>
  );
}

function ProductForm({ product }: { product: api.Product }) {
  const { t, f } = useI18n();
  const p = t.products.page;
  const editable = useCan()("catalog.write");
  const catalog = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const { id } = product;
  const read = (x: api.Product) => readProduct(x, catalog, f.typed);
  const { form, base, stale } = useVersionedForm({
    view: product,
    query: { queryKey: productQuery(id).queryKey, queryFn: ({ signal }) => api.getProduct({ id }, signal) },
    read,
    saved: p.saved,
    merge: mergeProducts,
    check: (v, from) => checkProduct(v, catalog, t, read(from)),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    save: (edits, version, _, from) =>
      api.updateProduct({ id, body: { version, changes: changesOf(edits, read(from), catalog.languages) } }),
  });
  const name = catalog.nameOf(namesIn(base.translations));
  const show = (field: string, v: unknown) => {
    if (field === "status") return named(t.products.statuses, String(v));
    if (field === "kind") return named(p.kinds, String(v));
    return typeof v === "string" && field.endsWith("qty") ? v || t.common.none : null;
  };
  return (
    <>
      <PageHeader title={name} back={{ to: "/products", label: t.products.title }}>
        <ProductStatus status={base.status} />
        <OpenInStore stores={base.stores} addresses={base.addresses} language={lang} />
        <BlocksLink kind="product" id={id} />
        <HistoryLink kind="product" id={id} />
        {editable && <Actions id={id} name={name} dirty={form.dirty} />}
      </PageHeader>
      <ReadOnly value={!editable}>
        <Form
          form={form}
          action={t.common.save}
          page
          extra={<span className="soft small">{form.dirty ? p.unsaved : p.allSaved}</span>}
        >
          <ProductFields {...{ id, form, lang, editable }} onLang={setLang} videos={base.videos} />
          <StaleNotice stale={stale} title={p.stale} label={(k) => named(t.codes.fields, k)} show={show} />
        </Form>
      </ReadOnly>
      <StockOfProduct id={id} />
    </>
  );
}

function Actions({ id, name, dirty }: { id: string; name: string; dirty: boolean }) {
  const { t } = useI18n();
  const p = t.products.page;
  const copy = useAction(async () => {
    const made = await api.copyProduct({ id });
    await navigate(`/products/${made.id}`);
    toast({ kind: "ok", text: p.copied });
  });
  const remove = useAction(async () => {
    if (!(await ask({ title: p.deleteTitle(name), text: p.deleteText, action: p.delete, danger: true }))) return;
    await api.deleteProduct({ id });
    toast({ kind: "ok", text: p.deleted });
    await navigate("/products", { force: true });
  });
  return (
    <>
      <Button
        look="quiet"
        icon={Copy}
        busy={copy.busy}
        // The copy is made of what is saved, and nobody expects to lose the latest edits in it.
        idle={dirty}
        title={dirty ? p.copyUnsaved : undefined}
        onClick={() => copy.start()}
      >
        {p.copy}
      </Button>
      <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
        {p.delete}
      </Button>
    </>
  );
}
