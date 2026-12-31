import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import * as api from "../../api/client.gen";
import { wordsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate, useLocation } from "../../lib/router";
import { changed } from "../../lib/same";
import { AreaField, CheckField, SelectField, TextField } from "../../ui/Field";
import { Card, Form, Loaded } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import css from "./content.module.css";
import { OfStore } from "./OfStore";

export default function WordsPage() {
  const { t } = useI18n();
  return (
    <OfStore title={t.content.words.title} intro={t.content.words.intro}>
      {(store) => <Languages store={store} />}
    </OfStore>
  );
}
function Languages({ store }: { store: api.StoreView }) {
  const { t, f } = useI18n();
  const { path, query } = useLocation();
  const asked = query.get("language") ?? "";
  const locale = store.locales.includes(asked) ? asked : store.default_locale;
  // Through the address, like going to another page: it asks about what has not been saved.
  const setLocale = (language: string) => {
    const next = new URLSearchParams(query);
    next.set("language", language);
    void navigate(`${path}?${next}`, { replace: true });
  };
  const words = useQuery(wordsQuery(store.id, locale));
  return (
    <div className="stack">
      {store.locales.length > 1 && (
        <SelectField label={t.content.words.language} value={locale} onChange={setLocale}>
          {store.locales.map((l) => (
            <option key={l} value={l}>
              {f.language(l)}
            </option>
          ))}
        </SelectField>
      )}
      <Loaded query={words}>{(all) => <WordsForm key={locale} {...{ store: store.id, locale, all }} />}</Loaded>
    </div>
  );
}

function WordsForm({ store, locale, all }: { store: string; locale: string; all: api.Word[] }) {
  const { t, f } = useI18n();
  const w = t.content.words;
  const editable = useCan()("content.write");
  const [text, setText] = useState("");
  const [only, setOnly] = useState(false);
  const initial = useMemo(() => ({ words: Object.fromEntries(all.map((x) => [x.key, x.own ?? ""])) }), [all]);
  const form = useForm({
    initial,
    submit: ({ words }, base) => {
      const edits = Object.entries(changed(words, base.words)).map(([k, v]) => [k, v?.trim() || null]);
      return api.saveWords({ store, locale, body: { words: Object.fromEntries(edits) } });
    },
    done: () => toast({ kind: "ok", text: w.saved }),
  });
  form.zone("words");
  const { words } = form.values;
  const foreign = all.some((x) => x.theme_locale !== locale && !x.own);
  const wanted = text.trim().toLocaleLowerCase();
  const shown = all.filter((x) => {
    // What is wrong has to be seen whatever is being looked for.
    if (form.errors[`words.${x.key}`]) return true;
    if (only && !words[x.key]) return false;
    return `${x.key} ${x.theme} ${words[x.key]}`.toLocaleLowerCase().includes(wanted);
  });
  return (
    <ReadOnly value={!editable}>
      <Form form={form} action={t.common.save} page>
        <Card about={foreign ? w.foreign(f.language(locale)) : undefined} title={w.all}>
          <div className="stack">
            <TextField label={w.find} type="search" autoComplete="off" value={text} onChange={setText} />
            <CheckField label={w.onlyOwn} value={only} onChange={setOnly} />
          </div>
          <div className={css.words}>
            {shown.map((x) => (
              <div key={x.key} className={css.word}>
                <div>
                  <p className="small soft">{x.key}</p>
                  <pre lang={x.theme_locale}>{x.theme}</pre>
                </div>
                <AreaField
                  label={`${w.own}: ${x.key}`}
                  hideLabel
                  wide
                  spellCheck
                  placeholder={x.theme}
                  value={words[x.key] ?? ""}
                  onChange={(v) => form.update("words", (now) => ({ ...now, [x.key]: v }), `words.${x.key}`)}
                  error={form.errors[`words.${x.key}`]}
                />
              </div>
            ))}
            {!shown.length && <p className="soft">{t.controls.nothingFound}</p>}
          </div>
        </Card>
      </Form>
    </ReadOnly>
  );
}
