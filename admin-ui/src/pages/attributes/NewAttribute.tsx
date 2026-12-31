import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { labelLanguage } from "../catalog/LabelField";
import { AttributeFields } from "./AttributeFields";
import { bodyOf, checkAttribute, EMPTY } from "./draft";

export default function NewAttribute() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.catalog.attributes.create}>
      <NewForm />
    </CatalogGate>
  );
}

function NewForm() {
  const { t } = useI18n();
  const a = t.catalog.attributes;
  const { languages, main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const form = useForm({
    initial: EMPTY,
    check: (v) => checkAttribute(v, main, t.codes.errors.required),
    failed: (fields) => setLang(labelLanguage(fields, lang)),
    submit: (v) => api.createAttribute({ body: bodyOf(v, languages) }),
    async done({ id }) {
      toast({ kind: "ok", text: a.created });
      await navigate(`/attributes/${id}`, { replace: true });
    },
  });
  return (
    <>
      <PageHeader title={a.create} back={{ to: "/attributes", label: a.title }} />
      <Form form={form} action={a.create} always page>
        <AttributeFields {...{ form, lang }} onLang={setLang} editable fresh />
      </Form>
    </>
  );
}
