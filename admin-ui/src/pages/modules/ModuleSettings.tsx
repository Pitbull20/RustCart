import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { moduleSettingsQuery, storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { navigate } from "../../lib/router";
import { Callout } from "../../ui/Callout";
import { SelectField } from "../../ui/Field";
import { Card, Form, Loaded } from "../../ui/Page";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { SchemaField } from "./SchemaFields";
import css from "./SettingsForm.module.css";
import {
  type Draft,
  editsOf,
  kindOf,
  mistakes,
  propertiesOf,
  readDraft,
  type Schema,
  schemaAt,
  titleOf,
  toDraft,
} from "./schema";

export function ModuleSettings({ module: m }: { module: api.ModuleView }) {
  const { t } = useI18n();
  const can = useCan();
  const [store, setStore] = useState<string | null>(null);
  const stores = useQuery({ ...storesQuery, enabled: can("store.read") });
  const view = useQuery(moduleSettingsQuery(m.id, store));
  const schema = m.settings_schema as unknown as Schema | null;
  if (!schema || !propertiesOf(schema).length) {
    return (
      <Card>
        <p>{t.modules.noSettings}</p>
      </Card>
    );
  }
  /** Goes through the router only to be asked about unsaved changes. */
  const choose = async (id: string) => {
    if (await navigate(`/modules/${m.id}/settings`, { replace: true })) setStore(id || null);
  };
  return (
    <Card>
      <div className="stack">
        {(stores.data?.length ?? 0) > 1 && (
          <SelectField label={t.modules.scope} hint={t.modules.scopeHint} value={store ?? ""} onChange={(id) => void choose(id)}>
            <option value="">{t.modules.scopeAll}</option>
            {stores.data?.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </SelectField>
        )}
        <Loaded query={view}>
          {(data) => <SettingsForm key={store} module={m} schema={schema} store={store} view={data} />}
        </Loaded>
      </div>
    </Card>
  );
}

interface Props {
  module: api.ModuleView;
  schema: Schema;
  store: string | null;
  view: api.SettingsView;
}
function SettingsForm({ module: m, schema, store, view }: Props) {
  const { t, f, lang } = useI18n();
  const editable = useCan()("setting.write");
  const { queryKey } = moduleSettingsQuery(m.id, store);
  const put = (values: Record<string, unknown>, version: number) =>
    api.putModuleSettings({ id: m.id, store, body: { values, version } });
  const { form, base, stale } = useVersionedForm<api.SettingsView, Record<string, Draft>>({
    view,
    saved: t.system.settings.saved,
    query: { queryKey, queryFn: ({ signal }) => api.moduleSettings({ id: m.id, store }, signal) },
    read: (v) => toDraft(schema, v.effective) as Record<string, Draft>,
    check: (draft, from) => ({
      ...mistakes(schema, draft, t, f.number),
      ...Object.fromEntries(
        propertiesOf(schema)
          .filter(([k, p]) => kindOf(p) === "secret" && !store && schema.required?.includes(k))
          .filter(([k]) => draft[k] === null || (draft[k] === undefined && !from.secrets.includes(k)))
          .map(([k]) => [k, t.codes.errors.required]),
      ),
    }),
    save: (_, version, draft, from) => put(editsOf(schema, draft, from.effective), version),
    explain(e) {
      const pattern = e.code === "bad_value" && e.field ? schemaAt(schema, e.field)?.pattern : undefined;
      return pattern && t.modules.badFormat(pattern);
    },
  });
  const inherit = useAction((key: string) => put({ [key]: null }, base.version), t.system.settings.saved);
  const empty = !Object.keys(base.effective).length;
  const show = (k: string, draft: unknown) => {
    const v = readDraft(schema.properties?.[k] ?? {}, draft);
    return typeof v === "string" ? v : (JSON.stringify(v) ?? t.common.none);
  };
  return (
    <fieldset disabled={!editable}>
      <Form form={form} action={t.common.save} always={empty}>
        {m.state === "installed" && !empty && !form.dirty && <Callout tone="good">{t.modules.saveFirst}</Callout>}
        {propertiesOf(schema).map(([k, p]) => (
          <div key={k}>
            <SchemaField
              // After saving, a secret goes back to "saved".
              key={kindOf(p) === "secret" ? `${base.version}${base.secrets.includes(k)}` : undefined}
              schema={p}
              name={k}
              path={k}
              value={form.values[k]}
              onChange={(v) => form.set(k, v)}
              errorOf={form.error}
              required={schema.required?.includes(k)}
              saved={base.secrets.includes(k)}
            />
            {store && (
              <Origin
                own={k in base.own || base.secrets.includes(k)}
                secret={kindOf(p) === "secret"}
                name={titleOf(p, k, lang)}
                onInherit={editable && !form.dirty && k in base.own ? () => inherit.start(k) : undefined}
              />
            )}
          </div>
        ))}
        <StaleNotice stale={stale} label={(k) => titleOf(schema.properties?.[k] ?? {}, k, lang)} show={show} />
      </Form>
    </fieldset>
  );
}

/** For one store: whether the value is its own or comes from the common ones. */
function Origin({ own, secret, name, onInherit }: { own: boolean; secret: boolean; name: string; onInherit?: () => void }) {
  const { t } = useI18n();
  return (
    <p className={css.origin}>
      {own ? t.modules.own : secret ? t.modules.secretCommon : t.modules.inherited}
      {onInherit && (
        <button type="button" onClick={onInherit}>
          {t.modules.useCommon}
          <span className="sr-only"> {name}</span>
        </button>
      )}
    </p>
  );
}
