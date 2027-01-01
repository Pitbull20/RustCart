import { useMemo, useState } from "react";
import { RichText } from "../../editor/RichText";
import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { AreaField, SelectField, TextField } from "../../ui/Field";
import { FoldCard } from "../../ui/FoldCard";
import { LangTabs } from "../../ui/LangTabs";
import { Card, Columns } from "../../ui/Page";
import { Videos } from "../../ui/Picture";
import { AddressField } from "../catalog/AddressField";
import { useCatalog } from "../catalog/Catalog";
import { SeoFields } from "../catalog/SeoFields";
import { StoresField } from "../catalog/StoresField";
import { isEmpty, isWrong } from "../catalog/texts";
import { RelatedCard, TagsField } from "./Around";
import { AttributeFields } from "./AttributeFields";
import type { ProductDraft, ProductTexts } from "./draft";
import { KindAndQuantity } from "./KindAndQuantity";
import { Photos } from "./Photos";
import { Placing } from "./Placing";
import css from "./ProductFields.module.css";
import { type VariantDraft, withoutLost } from "./variants/draft";
import { Codes, Prices, Sizes } from "./variants/VariantFields";
import { VariantsCard } from "./variants/VariantsCard";

interface Props {
  form: FormOf<ProductDraft>;
  /** Which language the texts are shown in. The form opens the one that has a mistake. */
  lang: string;
  onLang: (lang: string) => void;
  editable: boolean;
  /** Which of the saved files are videos. */
  videos?: string[];
  /** Unless it is being created. */
  id?: string;
}
const NONE: string[] = [];

/** All fields of a product: the same for a new one and for an existing one. */
export function ProductFields(props: Props) {
  const { form, lang, onLang, editable, videos = NONE } = props;
  const { t, f } = useI18n();
  const p = t.products.page;
  const { languages } = useCatalog();
  form.zone("translations");
  form.zone("addresses");
  const texts = form.values.translations;
  const text = texts[lang];
  const at = (field: string) => `translations.${lang}.${field}`;
  const set = (field: keyof ProductTexts, value: string) =>
    form.update("translations", (all) => ({ ...all, [lang]: { ...all[lang], [field]: value } as ProductTexts }), at(field));
  const setAddress = (value: string) => form.update("addresses", (all) => ({ ...all, [lang]: value }), `addresses.${lang}`);
  const [uploaded, setUploaded] = useState<string[]>([]);
  const allVideos = useMemo(() => [...videos, ...uploaded], [videos, uploaded]);
  if (!text) return null;
  /** Languages in which something is written for search engines. */
  const described = languages.filter((l) => texts[l]?.meta_title.trim() || texts[l]?.meta_description.trim());
  const wrongIn = (fields: RegExp) => Object.keys(form.errors).some((k) => fields.test(k));
  const tabs = (
    <LangTabs
      languages={languages}
      value={lang}
      onChange={onLang}
      filled={(l) => !isEmpty(texts[l])}
      wrong={(l) => isWrong(form.errors, l)}
    />
  );
  const wire = (field: keyof ProductTexts) => ({
    value: text[field],
    onChange: (value: string) => set(field, value),
    error: form.errors[at(field)],
    autoComplete: "off",
    wide: true,
  });
  return (
    <Videos value={allVideos}>
      <Columns side={<Side {...props} />}>
        <Card>
          <div className="stack">
            {tabs}
            <TextField label={p.name} required={lang === languages[0]} {...wire("name")} />
            <AreaField label={p.summary} hint={p.summaryHint} optional {...wire("summary")} />
          </div>
        </Card>
        {!form.values.options.length && <Selling {...props} />}
        <Photos
          value={form.values.media}
          update={(change) => {
            form.update("media", change);
            // A variant can only be shown on a picture that the product has.
            form.update("variants", (all) => withoutLost(all, change(form.values.media)));
          }}
          onVideo={(id) => setUploaded((all) => [...all, id])}
          error={form.error("media")}
          errorOf={(n) => form.error(`media.${n}`)}
          editable={editable}
        />
        <VariantsCard form={form} editable={editable} />
        <Card>
          <div className="stack">
            {tabs}
            <RichText key={lang} label={p.description} disabled={!editable} {...wire("description_html")} />
            <TagsField key={`tags-${lang}`} form={form} lang={lang} />
          </div>
        </Card>
        <AttributeFields {...props} />
        <RelatedCard form={form} id={props.id} />
        <FoldCard
          title={t.catalog.seo}
          summary={described.length ? p.seoFilled(f.list(described.map(f.language))) : p.seoUsual}
          start={described.length > 0}
          wrong={wrongIn(/^(translations\.[^.]+\.meta_|addresses\.)/)}
        >
          <div className="stack">
            <p className="small soft">{t.catalog.seoAbout}</p>
            {tabs}
            <AddressField
              language={lang}
              value={form.values.addresses[lang] ?? ""}
              saved={form.base.addresses[lang] ?? ""}
              named={!!text.name.trim()}
              stores={form.values.stores}
              onChange={setAddress}
              error={form.errors[`addresses.${lang}`]}
            />
            <SeoFields
              value={text}
              onChange={set}
              errorOf={(field) => form.errors[at(field)]}
              instead={{ meta_title: text.name, meta_description: text.summary }}
            />
          </div>
        </FoldCard>
      </Columns>
    </Videos>
  );
}

/** A product without options is its own only variant. */
function Selling({ form }: Props) {
  const { t } = useI18n();
  const s = t.products.selling;
  const { currencies } = useCatalog();
  const { variants, kind, status } = form.values;
  const variant = variants[0];
  form.zone("variants");
  if (!variant) return null;
  const fields = {
    variant,
    edit: (change: Partial<VariantDraft>, at: string) =>
      form.update("variants", (all) => all.map((v, n) => (n ? v : { ...v, ...change })), `variants.0.${at}`),
    errorOf: (field: string) => form.errors[`variants.0.${field}`],
  };
  const free = currencies.every((c) => !variant.prices[c.code]?.amount.trim());
  return (
    <Card title={s.title}>
      <div className={css.selling}>
        <Prices {...fields} />
        {free && status === "active" && <p className="small soft">{s.noPriceActive}</p>}
        <Codes {...fields} />
        {kind === "physical" && <Sizes {...fields} />}
      </div>
    </Card>
  );
}

const STATUSES = ["active", "draft", "archived"];

function Side({ form, editable }: Props) {
  const { t } = useI18n();
  const p = t.products.page;
  const { status, stores } = form.values;
  return (
    <>
      <Card>
        <div className="stack">
          <SelectField label={p.status} hint={t.products.statusAbout[status]} {...form.field("status")}>
            {STATUSES.map((s) => (
              <option key={s} value={s}>
                {t.products.statuses[s]}
              </option>
            ))}
          </SelectField>
          <StoresField value={stores} onChange={(v) => form.set("stores", v)} error={form.error("stores")} />
        </div>
      </Card>
      <Placing form={form} editable={editable} />
      <KindAndQuantity form={form} />
    </>
  );
}
