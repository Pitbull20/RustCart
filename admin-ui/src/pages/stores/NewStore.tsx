import { useMemo } from "react";
import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { SelectField, TextField } from "../../ui/Field";
import { Card, Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { localTimezone, TimezoneField } from "./TimezoneField";

// The browser knows the names of languages but gives no list of them. These are the ones shops are most often made in.
const LANGUAGES =
  "ar az be bg bn bs ca cs da de el en es et eu fa fi fil fr ga gl he hi hr hu hy id is it ja ka kk ko lt lv mk mn ms nb nl pl pt pt-BR ro sk sl sq sr sv ta th tr uk ur uz vi zh-Hans zh-Hant".split(
    " ",
  );

export default function NewStore() {
  const { t, f, lang } = useI18n();
  const form = useForm({
    initial: { name: "", code: "", locale: lang as string, currency: "", timezone: localTimezone() },
    required: ["name", "code", "currency"],
    submit: (body) => api.createStore({ body }),
    async done({ id }) {
      toast({ kind: "ok", text: t.shop.stores.created });
      await navigate(`/stores/${id}`);
    },
  });
  const languages = useMemo(
    () => LANGUAGES.map((id) => ({ id, name: f.language(id) })).sort((a, b) => f.compare(a.name, b.name)),
    [f],
  );
  const currencies = useMemo(
    () =>
      Intl.supportedValuesOf("currency")
        .map((id) => ({ id, name: f.currency(id) }))
        .sort((a, b) => f.compare(a.id, b.id)),
    [f],
  );
  return (
    <>
      <PageHeader
        title={t.shop.stores.create}
        intro={t.shop.stores.createIntro}
        back={{ to: "/stores", label: t.shop.stores.title }}
      />
      <Card>
        <Form form={form} action={t.shop.stores.create} always>
          <TextField label={t.shop.stores.name} hint={t.shop.stores.nameHint} autoComplete="off" {...form.field("name")} />
          <TextField
            label={t.shop.stores.code}
            hint={t.shop.stores.codeHint}
            autoComplete="off"
            spellCheck={false}
            maxLength={40}
            mono
            {...form.field("code")}
          />
          <SelectField label={t.shop.stores.language} {...form.field("locale")}>
            {languages.map((l) => (
              <option key={l.id} value={l.id}>
                {l.name}
              </option>
            ))}
          </SelectField>
          <SelectField label={t.shop.stores.currency} {...form.field("currency")}>
            <option value="">{t.common.choose}</option>
            {currencies.map((c) => (
              <option key={c.id} value={c.id}>
                {c.id} — {c.name}
              </option>
            ))}
          </SelectField>
          <TimezoneField {...form.field("timezone")} />
        </Form>
      </Card>
    </>
  );
}
