import * as api from "../../api/client.gen";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { labelLanguage } from "../catalog/LabelField";
import { checkPromotion, inputOf, NEW, readPromotion } from "./draft";
import { PromotionFields } from "./PromotionFields";

export default function NewPromotion(_: PageProps) {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.sales.promotions.create}>
      <NewForm />
    </CatalogGate>
  );
}
function NewForm() {
  const { t, f } = useI18n();
  const p = t.sales.promotions;
  const { main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const form = useForm({
    initial: readPromotion(NEW, f.typed),
    check: (v) => checkPromotion(v, main, t.codes.errors),
    failed: (fields) => setLang(labelLanguage(fields, lang)),
    submit: (v) => api.createPromotion({ body: inputOf(v) }),
    async done({ id }) {
      toast({ kind: "ok", text: p.created });
      await navigate(`/promotions/${id}`, { replace: true });
    },
  });
  return (
    <>
      <PageHeader title={p.create} back={{ to: "/promotions", label: p.title }} />
      <Form form={form} action={p.create} always page>
        <PromotionFields {...{ form, lang }} onLang={setLang} />
      </Form>
    </>
  );
}
