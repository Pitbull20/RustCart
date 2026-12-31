import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { SelectField, TextField } from "../../ui/Field";
import { Card, Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { CountryField } from "./CountryField";
import { useKnown } from "./known";
import { localTimezone, TimezoneField } from "./TimezoneField";

export default function NewStore() {
  const { t, lang } = useI18n();
  const form = useForm({
    initial: {
      name: "",
      code: "",
      locale: lang as string,
      currency: "",
      timezone: localTimezone(),
      country: null as string | null,
    },
    required: ["name", "code", "currency"],
    submit: (body) => api.createStore({ body }),
    async done({ id }) {
      toast({ kind: "ok", text: t.shop.stores.created });
      await navigate(`/stores/${id}`);
    },
  });
  const { languages, currencies } = useKnown();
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
                {c.name}
              </option>
            ))}
          </SelectField>
          <CountryField {...form.field("country")} />
          <TimezoneField {...form.field("timezone")} />
        </Form>
      </Card>
    </>
  );
}
