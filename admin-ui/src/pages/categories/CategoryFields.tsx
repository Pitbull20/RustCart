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
import { PictureField } from "../files/PictureField";
import type { CategoryDraft } from "./draft";

interface Props {
  form: FormOf<CategoryDraft>;
  /** Which language the texts are shown in. The form opens the one that has a mistake. */
  lang: string;
  onLang: (lang: string) => void;
  editable: boolean;
  /** Where the category lies. */
  place: string;
}
export function CategoryFields({ form, lang, onLang, editable, place }: Props) {
  const { t } = useI18n();
  const c = t.catalog.categories;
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
              label={c.shown}
              hint={c.shownHint}
              value={form.values.status === "active"}
              onChange={(on) => form.set("status", on ? "active" : "hidden")}
            />
            <StoresField value={form.values.stores} onChange={(v) => form.set("stores", v)} error={form.error("stores")} />
            <PictureField
              label={c.picture}
              value={form.values.media_id}
              onChange={(v) => form.set("media_id", v)}
              error={form.error("media_id")}
              disabled={!editable}
            />
            <div>
              <p className="strong">{c.parent}</p>
              <p>{place}</p>
              <p className="small soft">{c.parentHint}</p>
            </div>
          </div>
        </Card>
      }
    >
      <Card>
        <div className="stack">
          {tabs}
          <TextField
            label={c.name}
            required={lang === languages[0]}
            autoComplete="off"
            wide
            value={text.name}
            onChange={(v) => set("name", v)}
            error={form.errors[at("name")]}
          />
          <RichText
            key={lang}
            label={c.description}
            hint={c.descriptionHint}
            value={text.description_html}
            onChange={(v) => set("description_html", v)}
            error={form.errors[at("description_html")]}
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
            named={!!text.name.trim()}
            stores={form.values.stores}
            onChange={(v) => form.update("addresses", (all) => ({ ...all, [lang]: v }), `addresses.${lang}`)}
            error={form.errors[`addresses.${lang}`]}
          />
          <SeoFields
            value={text}
            onChange={set}
            errorOf={(field) => form.errors[at(field)]}
            instead={{ meta_title: text.name, meta_description: "" }}
          />
        </div>
      </Card>
    </Columns>
  );
}
