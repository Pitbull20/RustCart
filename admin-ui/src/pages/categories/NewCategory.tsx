import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate, useLocation } from "../../lib/router";
import { same } from "../../lib/same";
import { Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { useCategories } from "../catalog/categories";
import { WithStores } from "../catalog/StoresField";
import { checkNames, wrongLanguage } from "../catalog/texts";
import { CategoryFields } from "./CategoryFields";
import { changesOf, readCategory } from "./draft";

export default function NewCategory() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.catalog.categories.create}>
      <WithStores>{(stores) => <NewForm stores={stores} />}</WithStores>
    </CatalogGate>
  );
}

function NewForm({ stores }: { stores: string[] }) {
  const { t } = useI18n();
  const c = t.catalog.categories;
  const { languages, main_language: main } = useCatalog();
  const parent = useLocation().query.get("parent");
  const { categories } = useCategories();
  const [lang, setLang] = useTextLanguage();
  const form = useForm({
    initial: readCategory({ translations: {}, status: "active", media_id: null, stores }, languages),
    check: (v) => checkNames(v.translations, main, t.codes.errors.required),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    submit({ stores: chosen, ...v }, base) {
      const { translations } = changesOf(v, base);
      // Untouched means "in all of them", also in those that this person does not see.
      const where = same(chosen, base.stores) ? {} : { stores: chosen };
      return api.createCategory({ body: { parent_id: parent, changes: { ...v, ...where, translations } } });
    },
    async done({ id }) {
      toast({ kind: "ok", text: c.created });
      await navigate(`/categories/${id}`, { replace: true });
    },
  });
  return (
    <>
      <PageHeader title={c.create} back={{ to: "/categories", label: c.title }} />
      <Form form={form} action={c.create} always page>
        <CategoryFields {...{ form, lang }} onLang={setLang} editable place={(parent && categories?.pathOf(parent)) || c.top} />
      </Form>
    </>
  );
}
