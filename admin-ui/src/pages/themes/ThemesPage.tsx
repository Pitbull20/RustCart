import { useQuery } from "@tanstack/react-query";
import { ExternalLink, FileCode, Shirt } from "lucide-react";
import * as api from "../../api/client.gen";
import { storeThemeQuery, themesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { nameIn } from "../../lib/describe";
import { navigate, useLocation } from "../../lib/router";
import { Badge } from "../../ui/Bits";
import { Button, LinkButton, OutButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { ask } from "../../ui/Dialog";
import { CheckField, Field, SelectField, TextField } from "../../ui/Field";
import { Card, Form, Loaded } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { useStores } from "../catalog/StoresField";
import { canOpen, storeLink } from "../catalog/storeLink";
import { OfStore } from "../content/OfStore";
import { PictureField } from "../files/PictureField";
import { effective, ownOf, type Setting, unreadable, type Value } from "./settings";
import css from "./themes.module.css";

export default function ThemesPage() {
  const { t } = useI18n();
  return (
    <OfStore title={t.themes.title} intro={t.themes.intro}>
      {(store) => <OfOneStore store={store} />}
    </OfStore>
  );
}
function OfOneStore({ store }: { store: api.StoreView }) {
  const asked = useLocation().query.get("theme");
  const theme = useQuery(storeThemeQuery(store.id, asked));
  return (
    <div className="stack">
      <Themes store={store} now={theme.data} />
      <Loaded query={theme}>{(x) => <Tuning key={x.code} {...{ store }} theme={x} />}</Loaded>
    </div>
  );
}

function Themes({ store, now }: { store: api.StoreView; now?: api.StoreTheme }) {
  const { t } = useI18n();
  const x = t.themes;
  const can = useCan();
  const { path, query } = useLocation();
  const themes = useQuery(themesQuery);
  const wear = useAction(async (theme: api.ThemeLine) => {
    if (!(await ask({ title: x.wearTitle(theme.name), text: x.wearText, action: x.wear }))) return;
    await api.chooseTheme({ store: store.id, body: { theme: theme.code } });
    toast({ kind: "ok", text: x.worn });
  });
  const look = (code: string) => {
    const next = new URLSearchParams(query);
    next.set("theme", code);
    void navigate(`${path}?${next}`, { replace: true });
  };
  return (
    <Card title={x.all} about={x.allAbout} bare>
      <Loaded query={themes}>
        {(all) => (
          <ul className={css.themes}>
            {all.map((theme) => (
              <li key={theme.code} aria-current={theme.code === now?.code || undefined}>
                <div>
                  <p className="strong">
                    {theme.name || theme.code} <span className="small soft">{theme.version}</span>{" "}
                    {theme.code === now?.worn && <Badge tone="good">{x.isWorn}</Badge>}
                  </p>
                  <p className="small soft">{theme.problem ?? theme.description}</p>
                </div>
                <div className="row">
                  {theme.code !== now?.code && !theme.problem && <Button onClick={() => look(theme.code)}>{x.tune}</Button>}
                  {theme.code !== now?.worn && !theme.problem && can("content.write") && (
                    <Button icon={Shirt} busy={wear.busy} onClick={() => wear.start(theme)}>
                      {x.wear}
                    </Button>
                  )}
                  {can("theme.write") && (
                    <LinkButton look="quiet" icon={FileCode} to={`/themes/${theme.code}/files`}>
                      {x.files}
                    </LinkButton>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
      </Loaded>
    </Card>
  );
}

function Tuning({ store, theme }: { store: api.StoreView; theme: api.StoreTheme }) {
  const { t, lang } = useI18n();
  const x = t.themes;
  const editable = useCan()("content.write");
  const stores = useStores();
  const settings = theme.settings as Setting[];
  const { queryKey } = storeThemeQuery(store.id, theme.code);
  const { form, base, stale } = useVersionedForm({
    view: theme,
    query: { queryKey, queryFn: ({ signal }) => api.storeTheme({ store: store.id, theme: theme.code }, signal) },
    read: (view) => ({ values: effective(settings, view.values as Record<string, Value>) }),
    saved: x.saved,
    save: (_, version, { values }) =>
      api.tuneTheme({ store: store.id, code: theme.code, body: { values: ownOf(settings, values), version } }),
  });
  form.zone("values");
  const { values } = form.values;
  const set = (name: string, value: Value) => form.update("values", (all) => ({ ...all, [name]: value }), `values.${name}`);
  const nameOf = (name: string) => nameIn(settings.find((s) => s.name === name)?.label ?? {}, lang) || name;
  const open = stores && canOpen(store, stores) ? storeLink(store, store.default_locale, "", location) : null;
  const worn = base.worn === base.code;
  return (
    <ReadOnly value={!editable}>
      <Card title={x.tuning} about={worn ? x.tuningAbout : x.tuningOther}>
        <Form
          form={form}
          action={t.common.save}
          extra={
            open &&
            (form.dirty ? (
              <span className="small soft">{x.saveToSee}</span>
            ) : (
              <OutButton look="quiet" icon={ExternalLink} href={worn ? open : `${open}?theme=${base.trial}`}>
                {worn ? t.common.openInStore : x.tryOn}
              </OutButton>
            ))
          }
        >
          {base.problem && (
            <Callout tone="warn" title={x.broken}>
              <p className={css.problem}>{base.problem}</p>
            </Callout>
          )}
          <div className={css.settings}>
            {settings.map((s) => (
              <SettingField
                key={s.name}
                setting={s}
                value={values[s.name] ?? null}
                onChange={(v) => set(s.name, v)}
                error={form.errors[`values.${s.name}`]}
                warning={unreadable(s, values).map(nameOf)}
                editable={editable}
              />
            ))}
          </div>
          <StaleNotice stale={stale} label={() => x.tuning} show={() => null} />
        </Form>
      </Card>
    </ReadOnly>
  );
}

interface FieldProps {
  setting: Setting;
  value: Value;
  onChange: (value: Value) => void;
  error?: string;
  /** Names of colours on which this one cannot be read. */
  warning: string[];
  editable: boolean;
}
function SettingField({ setting: s, value, onChange, error, warning, editable }: FieldProps) {
  const { t, lang } = useI18n();
  const label = nameIn(s.label, lang);
  const hint = s.hint && nameIn(s.hint, lang);
  switch (s.kind) {
    case "color":
      return (
        <Field
          label={label}
          hint={warning.length ? <span className={css.warning}>{t.themes.unreadable(warning.join(", "))}</span> : hint}
          error={error}
        >
          {(w) => (
            <span className={css.color}>
              <input {...w} type="color" disabled={!editable} value={String(value)} onChange={(e) => onChange(e.target.value)} />
              <span className="nums">{String(value)}</span>
              {editable && value !== s.default && (
                <Button look="quiet" onClick={() => onChange(s.default)}>
                  {t.themes.reset}
                </Button>
              )}
            </span>
          )}
        </Field>
      );
    case "choice":
      return (
        <SelectField label={label} hint={hint} error={error} value={String(value)} onChange={onChange}>
          {s.choices.map((c) => (
            <option key={c.value} value={c.value}>
              {nameIn(c.label, lang)}
            </option>
          ))}
        </SelectField>
      );
    case "number":
      return (
        <Field label={label} hint={hint} error={error}>
          {(w) => (
            <span className={css.color}>
              <input
                {...w}
                type="range"
                disabled={!editable}
                min={s.min}
                max={s.max}
                step={(s.max - s.min) / 24 || 1}
                value={Number(value)}
                onChange={(e) => onChange(Number(e.target.value))}
              />
              <span className="nums">
                {Math.round(Number(value) * 100) / 100} {s.unit}
              </span>
            </span>
          )}
        </Field>
      );
    case "switch":
      return <CheckField label={label} hint={hint} error={error} value={value === true} onChange={onChange} />;
    case "text":
      return (
        <TextField
          label={label}
          hint={hint}
          error={error}
          autoComplete="off"
          wide
          value={String(value ?? "")}
          onChange={onChange}
        />
      );
    case "picture":
      return (
        <PictureField
          label={label}
          hint={hint}
          error={error}
          value={typeof value === "string" ? value : null}
          onChange={onChange}
          disabled={!editable}
        />
      );
  }
}
