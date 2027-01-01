import { useQuery } from "@tanstack/react-query";
import { Send } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { mailQuery } from "../../api/queries";
import { useCan, useCanIn, useMe } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import type { FieldErrors, FormOf } from "../../lib/form";
import { navigate, useLocation } from "../../lib/router";
import { Button } from "../../ui/Button";
import { Callout, Problem } from "../../ui/Callout";
import { SelectField, TextField } from "../../ui/Field";
import { Card, Form, Loaded, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { useStores } from "../catalog/StoresField";
import { SecretField } from "../modules/SchemaFields";
import { isPort, type MailDraft, mailOf, needsPassword, readMail, SECURITIES, type Security, USUAL } from "./draft";
import css from "./mail.module.css";

/** Common settings, and those of a store on top of them. Which ones are open is a part of the address. */
export default function MailPage() {
  const { t } = useI18n();
  const m = t.mail;
  const { query } = useLocation();
  const may = useCanIn();
  const everywhere = useCan()("setting.read");
  const stores = (useStores() ?? []).filter((s) => may(s.id, "setting.read"));
  const store = (stores.find((s) => s.id === query.get("store")) ?? (everywhere ? null : stores[0]))?.id ?? null;
  const view = useQuery({ ...mailQuery(store), enabled: everywhere || store !== null });
  const choose = (id: string) => void navigate(id ? `/mail?store=${id}` : "/mail", { replace: true });
  return (
    <>
      <PageHeader title={m.title} intro={m.intro}>
        {(stores.length > 1 || store) && (
          <SelectField label={m.scope} hideLabel value={store ?? ""} onChange={choose}>
            {everywhere && <option value="">{m.common}</option>}
            {stores.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </SelectField>
        )}
        <HistoryLink kind="setting" id="core.mail" />
      </PageHeader>
      <Loaded query={view}>{(v) => <MailForm key={store} view={v} store={store} stores={stores} />}</Loaded>
    </>
  );
}

function MailForm({ view, store, stores }: { view: api.MailView; store: string | null; stores: api.StoreView[] }) {
  const { t } = useI18n();
  const m = t.mail;
  const everywhere = useCan()("secret.write");
  const may = useCanIn();
  const editable = store ? may(store, "secret.write") : everywhere;
  const { queryKey } = mailQuery(store);
  const { form, base, stale } = useVersionedForm<api.MailView, MailDraft>({
    view,
    query: { queryKey, queryFn: ({ signal }) => api.getMail({ store }, signal) },
    read: readMail,
    saved: m.saved,
    check(d, from) {
      const wrong: FieldErrors = {};
      const { mail } = mailOf(d);
      if (store && d.own && !mail.host) wrong.host = t.codes.errors.required;
      if (mail.host && !mail.from && !store) wrong.from = t.codes.errors.required;
      if (mail.host && !isPort(d.port)) wrong.port = t.codes.errors.bad_number;
      if (needsPassword(d, from) && d.password == null) wrong.password = t.codes.errors.password_again;
      return wrong;
    },
    save: (_, version, d) => api.saveMail({ store, body: { version, ...mailOf(d) } }),
  });
  const v = form.values;
  const common = view.common;
  const inCommon = (value: string | undefined, hint: string) => (common ? `${hint} ${m.asInCommon(value ?? "")}` : hint);
  return (
    <ReadOnly value={!editable}>
      <div className="stack">
        {base.ready ? (
          <Callout tone="good">{m.ready}</Callout>
        ) : (
          <Callout tone="warn" title={m.notReady}>
            {m.notReadyText}
          </Callout>
        )}
        <Form form={form} action={t.common.save} page>
          <Card title={m.server} about={m.serverAbout}>
            <div className="stack">
              {common && (
                <SelectField label={m.which} value={v.own ? "own" : "common"} onChange={(x) => form.set("own", x === "own")}>
                  <option value="common">{m.asCommon(common.host ?? "")}</option>
                  <option value="own">{m.ownServer}</option>
                </SelectField>
              )}
              {v.own && <Server form={form} base={base} />}
            </div>
          </Card>
          <Card title={m.letters}>
            <div className="stack">
              <TextField
                label={m.from}
                hint={inCommon(common?.from, m.fromHint)}
                optional={!!common}
                inputMode="email"
                autoComplete="off"
                spellCheck={false}
                {...form.field("from")}
              />
              <TextField
                label={m.notify}
                hint={inCommon(common?.notify, m.notifyHint)}
                optional
                wide
                autoComplete="off"
                spellCheck={false}
                {...form.field("notify")}
              />
            </div>
          </Card>
          <StaleNotice
            stale={stale}
            label={(k) => (k === "from" ? m.from : k === "own" ? m.which : named(t.codes.fields, k))}
            show={(k, x) => (k === "own" ? (x ? m.ownServer : m.asCommon("")) : String(x ?? "") || t.common.none)}
          />
        </Form>
        {editable && stores.length > 0 && <Test store={store} stores={stores} dirty={form.dirty} ready={base.ready} />}
      </div>
    </ReadOnly>
  );
}

function Server({ form, base }: { form: FormOf<MailDraft>; base: api.MailView }) {
  const { t } = useI18n();
  const m = t.mail;
  const v = form.values;
  const again = needsPassword(v, base);
  return (
    <>
      <TextField label={m.host} hint={m.hostHint} inputMode="url" autoComplete="off" spellCheck={false} {...form.field("host")} />
      <div className={css.pair}>
        <SelectField
          label={m.security}
          value={v.security}
          onChange={(x) => form.set("security", x as Security)}
          error={form.error("security")}
        >
          {SECURITIES.map((x) => (
            <option key={x} value={x}>
              {m.securities[x]}
            </option>
          ))}
        </SelectField>
        <TextField
          label={m.port}
          hint={m.portHint(String(USUAL[v.security]))}
          optional
          inputMode="numeric"
          autoComplete="off"
          {...form.field("port")}
        />
      </div>
      {v.security === "none" && <Callout tone="warn">{m.noSecurity}</Callout>}
      <TextField label={m.user} hint={m.userHint} optional autoComplete="off" spellCheck={false} {...form.field("user")} />
      {v.user.trim() && (
        <SecretField
          // After saving it goes back to "saved". For another server the kept one is of no use, so there is a field at once.
          key={`${base.version}${base.has_password}${again}`}
          label={m.password}
          name="password"
          hint={again && !form.errors.password ? m.passwordAgain : m.passwordHint}
          error={form.error("password")}
          saved={base.has_password && !again}
          value={v.password}
          onChange={(x) => form.set("password", x)}
        />
      )}
    </>
  );
}

/** Whether letters really come. What the mail server says is shown as it is: this is what people look for on the web. */
function Test(p: { store: string | null; stores: api.StoreView[]; dirty: boolean; ready: boolean }) {
  const { t } = useI18n();
  const m = t.mail;
  const me = useMe();
  const [to, setTo] = useState(me.email ?? "");
  const [last, setLast] = useState<{ to: string; trouble?: string | null } | null>(null);
  // Common settings are tried in the name of any store.
  const store = p.store ?? p.stores[0]?.id ?? "";
  const send = useAction(
    async () => {
      setLast(null);
      const { trouble } = await api.testMail({ body: { store, common: !p.store, to: to.trim() } });
      return { to: to.trim(), trouble };
    },
    setLast,
    { inline: true },
  );
  const idle = p.dirty || !p.ready || !to.trim();
  return (
    <Card title={m.test} about={m.testAbout}>
      <div className="stack">
        <div className={css.test}>
          <TextField
            label={m.to}
            type="email"
            autoComplete="email"
            value={to}
            onChange={setTo}
            onEnter={() => !idle && !send.busy && send.start()}
          />
          <Button icon={Send} busy={send.busy} idle={idle} onClick={() => send.start()}>
            {m.send}
          </Button>
        </div>
        {p.dirty && <p className="small soft">{m.saveFirst}</p>}
        <Problem error={send.problem} />
        <div role="status" className={last ? undefined : "sr-only"}>
          {last &&
            (last.trouble ? (
              <Callout tone="bad" title={m.refused}>
                <code className={css.words}>{last.trouble}</code>
              </Callout>
            ) : (
              <Callout tone="good" title={m.sent(last.to)}>
                {m.sentText}
              </Callout>
            ))}
        </div>
      </div>
    </Card>
  );
}
