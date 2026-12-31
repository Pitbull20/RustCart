import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { same } from "../../lib/same";
import { Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { WithStores } from "../catalog/StoresField";
import { checkTexts, wrongLanguage } from "../catalog/texts";
import { changesOf, readPage } from "./draft";
import { PageFields } from "./PageFields";

export default function NewPage() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.content.pages.create}>
      <WithStores>{(stores) => <NewForm stores={stores} />}</WithStores>
    </CatalogGate>
  );
}

function NewForm({ stores }: { stores: string[] }) {
  const { t } = useI18n();
  const p = t.content.pages;
  const { languages, main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const form = useForm({
    initial: readPage({ translations: {}, addresses: {}, status: "published", stores }, languages),
    check: (v) => checkTexts(v.translations, "title", main, t.codes.errors.required),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    submit({ stores: chosen, ...v }, base) {
      // Untouched means "in all of them", also in those that this person does not see.
      const where = same(chosen, base.stores) ? {} : { stores: chosen };
      return api.createPage({ body: { ...changesOf(v, base), ...where } });
    },
    async done({ id }) {
      toast({ kind: "ok", text: p.created });
      await navigate(`/pages/${id}`, { replace: true });
    },
  });
  return (
    <>
      <PageHeader title={p.create} back={{ to: "/pages", label: p.title }} />
      <Form form={form} action={p.create} always page>
        <PageFields {...{ form, lang }} onLang={setLang} editable />
      </Form>
    </>
  );
}
