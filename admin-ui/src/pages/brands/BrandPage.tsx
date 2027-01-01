import { useQuery } from "@tanstack/react-query";
import { Package, Trash2 } from "lucide-react";
import * as api from "../../api/client.gen";
import { brandQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { RichText } from "../../editor/RichText";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import type { FormOf } from "../../lib/form";
import { navigate } from "../../lib/router";
import { merge } from "../../lib/same";
import { Button, LinkButton } from "../../ui/Button";
import { ask } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { LangTabs } from "../../ui/LangTabs";
import { Card, Columns, Form, Loaded, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { OpenInStore } from "../catalog/OpenInStore";
import { SeoFields } from "../catalog/SeoFields";
import { useStores } from "../catalog/StoresField";
import { isEmpty, isWrong, wrongLanguage } from "../catalog/texts";
import { PictureField } from "../files/PictureField";
import { type BrandDraft, changesOf, readBrand } from "./draft";

export default function BrandPage({ params }: PageProps) {
  const { t } = useI18n();
  const brand = useQuery(brandQuery(params.id ?? ""));
  return (
    <CatalogGate title={t.catalog.brands.title}>
      <Loaded query={brand}>{(b) => <BrandForm brand={b} />}</Loaded>
    </CatalogGate>
  );
}

function BrandForm({ brand }: { brand: api.Brand }) {
  const { t } = useI18n();
  const b = t.catalog.brands;
  const { id } = brand;
  const editable = useCan()("catalog.write");
  const { languages } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const stores = useStores()?.map((s) => s.id) ?? [];
  const { queryKey } = brandQuery(id);
  const { form, base, stale } = useVersionedForm({
    view: brand,
    query: { queryKey, queryFn: ({ signal }) => api.getBrand({ id }, signal) },
    read: (x) => readBrand(x, languages),
    saved: b.saved,
    merge,
    check: (v): Record<string, string> => (v.name.trim() ? {} : { name: t.codes.errors.required }),
    failed: (fields) => setLang(wrongLanguage(fields, lang)),
    save: (edits, version, _, from) =>
      api.updateBrand({ id, body: { version, changes: changesOf(edits, readBrand(from, languages)) } }),
  });
  const remove = useAction(async () => {
    if (!(await ask({ title: b.deleteTitle(base.name), text: b.deleteText, action: t.common.delete, danger: true }))) return;
    await api.deleteBrand({ id });
    toast({ kind: "ok", text: b.deleted });
    await navigate("/brands", { force: true });
  });
  return (
    <>
      <PageHeader title={base.name} back={{ to: "/brands", label: b.title }}>
        <OpenInStore stores={stores} addresses={{ [lang]: base.address }} language={lang} />
        <LinkButton look="quiet" icon={Package} to={`/products?brand=${id}`}>
          {b.showProducts}
        </LinkButton>
        <HistoryLink kind="brand" id={id} />
        {editable && (
          <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
            {t.common.delete}
          </Button>
        )}
      </PageHeader>
      <ReadOnly value={!editable}>
        <Form form={form} action={t.common.save} page>
          <BrandFields {...{ form, lang, editable }} onLang={setLang} />
          <StaleNotice
            stale={stale}
            title={b.stale}
            label={(k) => named(t.codes.fields, k)}
            show={(k, v) => (k === "name" || k === "address" ? String(v) : null)}
          />
        </Form>
      </ReadOnly>
    </>
  );
}

interface FieldsProps {
  form: FormOf<BrandDraft>;
  lang: string;
  onLang: (lang: string) => void;
  editable: boolean;
}
function BrandFields({ form, lang, onLang, editable }: FieldsProps) {
  const { t } = useI18n();
  const b = t.catalog.brands;
  const a = t.catalog.address;
  const { languages } = useCatalog();
  form.zone("translations");
  const texts = form.values.translations;
  const text = texts[lang];
  if (!text) return null;
  const at = (field: string) => `translations.${lang}.${field}`;
  const set = (field: keyof typeof text, value: string) =>
    form.update("translations", (all) => ({ ...all, [lang]: { ...text, ...all[lang], [field]: value } }), at(field));
  const tabs = (
    <LangTabs
      languages={languages}
      value={lang}
      onChange={onLang}
      filled={(l) => !isEmpty(texts[l])}
      wrong={(l) => isWrong(form.errors, l)}
    />
  );
  return (
    <Columns
      side={
        <Card>
          <PictureField label={b.logo} {...form.field("media_id")} disabled={!editable} />
        </Card>
      }
    >
      <Card>
        <div className="stack">
          <TextField label={b.name} hint={b.nameHint} autoComplete="off" wide {...form.field("name")} required />
          {tabs}
          <RichText
            key={lang}
            label={b.description}
            hint={b.descriptionHint}
            value={text.description_html}
            onChange={(v) => set("description_html", v)}
            error={form.errors[at("description_html")]}
            disabled={!editable}
          />
        </div>
      </Card>
      <Card title={t.catalog.seo} about={t.catalog.seoAbout}>
        <div className="stack">
          <TextField
            label={a.label}
            hint={form.base.address && !form.values.address.trim() ? a.renewed : b.addressHint}
            prefix="/"
            placeholder={a.fromName}
            autoComplete="off"
            spellCheck={false}
            wide
            {...form.field("address")}
          />
          {tabs}
          <SeoFields
            value={text}
            onChange={set}
            errorOf={(field) => form.errors[at(field)]}
            instead={{ meta_title: form.values.name, meta_description: "" }}
          />
        </div>
      </Card>
    </Columns>
  );
}
