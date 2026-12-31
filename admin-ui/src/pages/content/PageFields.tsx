import { RichText } from "../../editor/RichText";
import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { CheckField, TextField } from "../../ui/Field";
import { LangTabs } from "../../ui/LangTabs";
import { Card, Columns } from "../../ui/Page";
import { AddressField } from "../catalog/AddressField";
import { useCatalog } from "../catalog/Catalog";
import { SeoFields } from "../catalog/SeoFields";
import { StoresField } from "../catalog/StoresField";
import { isEmpty, isWrong } from "../catalog/texts";
import type { PageDraft } from "./draft";

interface Props {
  form: FormOf<PageDraft>;
  /** Which language the texts are shown in. The form opens the one that has a mistake. */
  lang: string;
  onLang: (lang: string) => void;
  editable: boolean;
}
export function PageFields({ form, lang, onLang, editable }: Props) {
  const { t } = useI18n();
  const p = t.content.pages;
  const { languages } = useCatalog();
  form.zone("translations");
  form.zone("addresses");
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
          <div className="stack">
            <CheckField
              label={p.published}
              hint={p.publishedHint}
              value={form.values.status === "published"}
              onChange={(on) => form.set("status", on ? "published" : "draft")}
            />
            <StoresField value={form.values.stores} onChange={(v) => form.set("stores", v)} error={form.error("stores")} />
          </div>
        </Card>
      }
    >
      <Card>
        <div className="stack">
          {tabs}
          <TextField
            label={p.name}
            required={lang === languages[0]}
            autoComplete="off"
            wide
            value={text.title}
            onChange={(v) => set("title", v)}
            error={form.errors[at("title")]}
          />
          <RichText
            key={lang}
            label={p.body}
            value={text.body_html}
            onChange={(v) => set("body_html", v)}
            error={form.errors[at("body_html")]}
            disabled={!editable}
          />
        </div>
      </Card>
      <Card title={t.catalog.seo} about={t.catalog.seoAbout}>
        <div className="stack">
          {tabs}
          <AddressField
            language={lang}
            value={form.values.addresses[lang] ?? ""}
            saved={form.base.addresses[lang] ?? ""}
            named={!!text.title.trim()}
            stores={form.values.stores}
            onChange={(v) => form.update("addresses", (all) => ({ ...all, [lang]: v }), `addresses.${lang}`)}
            error={form.errors[`addresses.${lang}`]}
          />
          <SeoFields
            value={text}
            onChange={set}
            errorOf={(field) => form.errors[at(field)]}
            instead={{ meta_title: text.title, meta_description: "" }}
          />
        </div>
      </Card>
    </Columns>
  );
}
