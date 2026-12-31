import { useState } from "react";
import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { same } from "../../lib/same";
import { Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { WithStores } from "../catalog/StoresField";
import { wrongLanguage } from "../catalog/texts";
import { checkProduct } from "./check";
import { changesOf, emptyProduct } from "./draft";
import { ProductFields } from "./ProductFields";

export default function NewProduct() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.products.page.newTitle}>
      <WithStores>{(stores) => <NewForm stores={stores} />}</WithStores>
    </CatalogGate>
  );
}

function NewForm({ stores }: { stores: string[] }) {
  const { t } = useI18n();
  const p = t.products.page;
  const catalog = useCatalog();
  const [lang, setLang] = useTextLanguage();
  // Made once: the keys of new variants must not change while the form is being filled in.
  const [initial] = useState(() => emptyProduct(catalog, stores));
  const form = useForm({
    initial,
    check: (v) => checkProduct(v, catalog, t),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    submit({ stores: chosen, ...v }, base) {
      const body = changesOf(v, base, catalog.languages);
      // Untouched means "in all of them", also in those that this person does not see.
      return api.createProduct({ body: same(chosen, base.stores) ? body : { ...body, stores: chosen } });
    },
    async done({ id }) {
      toast({ kind: "ok", text: p.created });
      await navigate(`/products/${id}`, { replace: true });
    },
  });
  return (
    <>
      <PageHeader title={p.newTitle} back={{ to: "/products", label: t.products.title }} />
      <Form form={form} action={t.common.save} always page>
        <ProductFields {...{ form, lang }} onLang={setLang} editable />
      </Form>
    </>
  );
}
