import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { labelLanguage } from "../catalog/LabelField";
import { bodyOf, checkOption, EMPTY } from "./draft";
import { OptionFields } from "./OptionFields";

export default function NewOption() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.catalog.options.create}>
      <NewForm />
    </CatalogGate>
  );
}

function NewForm() {
  const { t } = useI18n();
  const o = t.catalog.options;
  const { languages, main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const form = useForm({
    initial: EMPTY,
    check: (v) => checkOption(v, main, t.codes.errors.required),
    failed: (fields) => setLang(labelLanguage(fields, lang)),
    submit: (v) => api.createOption({ body: bodyOf(v, languages) }),
    async done({ id }) {
      toast({ kind: "ok", text: o.created });
      await navigate(`/options/${id}`, { replace: true });
    },
  });
  return (
    <>
      <PageHeader title={o.create} back={{ to: "/options", label: o.title }} />
      <Form form={form} action={o.create} always page>
        <OptionFields {...{ form, lang }} onLang={setLang} editable />
      </Form>
    </>
  );
}
