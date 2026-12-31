import { useQuery } from "@tanstack/react-query";
import { Power } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { modulesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { localized, useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { Link, navigate } from "../../lib/router";
import { Facts, Tag } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Callout, TechnicalDetails } from "../../ui/Callout";
import { ask, Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { Card, Form, Loaded, NotFound, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { HistoryLink } from "../audit/HistoryLink";
import { Provides } from "./InstallPage";
import { ModuleLog } from "./ModuleLog";
import css from "./ModulePage.module.css";
import { ModuleSettings } from "./ModuleSettings";
import { ModuleStatus } from "./ModuleStatus";
import { manifestOf, moduleName, permissionsOf } from "./manifest";
import { PermissionList } from "./PermissionList";

const TABS = ["overview", "settings", "log"] as const;

export default function ModulePage({ params }: PageProps) {
  const { t, lang } = useI18n();
  const can = useCan();
  const modules = useQuery(modulesQuery);
  const tab = params.tab ?? "overview";
  if (!TABS.includes(tab as (typeof TABS)[number])) return <NotFound />;
  return (
    <Loaded query={modules}>
      {(list) => {
        const m = list.find((x) => x.id === params.id);
        if (!m) return <NotFound />;
        const intro = localized(manifestOf(m).description, lang);
        return (
          <>
            <PageHeader title={moduleName(m, lang)} back={{ to: "/modules", label: t.modules.title }} intro={intro}>
              <ModuleStatus state={m.state} />
              <HistoryLink kind="module" id={m.id} />
            </PageHeader>
            <div className="stack">
              <State module={m} />
              <div>
                <nav className={css.tabs} aria-label={moduleName(m, lang)}>
                  {TABS.filter((x) => x !== "settings" || can("setting.read")).map((x) => (
                    <Link
                      key={x}
                      to={x === "overview" ? `/modules/${m.id}` : `/modules/${m.id}/${x}`}
                      aria-current={x === tab ? "page" : undefined}
                    >
                      {t.modules.tabs[x]}
                    </Link>
                  ))}
                </nav>
                {tab === "overview" && <Overview module={m} />}
                {tab === "settings" && <ModuleSettings module={m} />}
                {tab === "log" && <ModuleLog id={m.id} />}
              </div>
            </div>
          </>
        );
      }}
    </Loaded>
  );
}

/** What is going on with the module and the one button that is needed right now. */
function State({ module: m }: { module: api.ModuleView }) {
  const { t } = useI18n();
  const manage = useCan()("module.manage");
  const removed = m.state === "uninstalled";
  const enable = useAction(
    () => api.switchModule({ id: m.id, body: { action: "enable" } }),
    removed ? t.modules.restored : t.modules.enabled,
  );
  const about = t.modules.stateAbout[m.state];
  if (!about && !m.last_error) return null;
  return (
    <Callout tone={m.state === "degraded" || (m.state === "active" && m.last_error) ? "bad" : "info"}>
      {about && <p>{about}</p>}
      {m.last_error && (
        <div>
          <p>{t.modules.lastError}:</p>
          <TechnicalDetails>{m.last_error}</TechnicalDetails>
        </div>
      )}
      {manage && m.state !== "active" && (
        <div>
          <Button look="main" icon={Power} busy={enable.busy} onClick={() => enable.start()}>
            {removed ? t.modules.restore : t.modules.enable}
          </Button>
        </div>
      )}
    </Callout>
  );
}

function Overview({ module: m }: { module: api.ModuleView }) {
  const { t, f } = useI18n();
  const manifest = manifestOf(m);
  const manage = useCan()("module.manage");
  const schedule = manifest.schedule ?? [];
  return (
    <div className="stack">
      <Card>
        <Facts
          rows={[
            ["ID", <Tag key="id">{m.id}</Tag>],
            [t.modules.version, m.version],
            [t.modules.signature, m.signed ? t.modules.signed : t.modules.unsigned],
            [t.modules.tables, m.tables_bytes > 0 && f.bytes(m.tables_bytes)],
            [t.modules.updated, f.dateTime(m.updated_at)],
            [
              t.modules.schedule,
              schedule.length > 0 && schedule.map((s) => <div key={s.task}>{t.modules.scheduleLine(s.task, s.cron)}</div>),
            ],
          ]}
        />
      </Card>
      <Provides manifest={manifest} />
      <Card title={t.modules.allowed}>
        <PermissionList asks={permissionsOf(manifest).map((key) => ({ key, granted: true }))} />
      </Card>
      {manage && <Manage module={m} />}
    </div>
  );
}

function Manage({ module: m }: { module: api.ModuleView }) {
  const { t, lang } = useI18n();
  const x = t.modules;
  const name = moduleName(m, lang);
  const [erasing, setErasing] = useState(false);
  const change = (action: api.Switch, question: { title: string; text: string; action: string }, done: string) => async () => {
    if (!(await ask({ ...question, danger: action !== "rollback" }))) return;
    await api.switchModule({ id: m.id, body: { action } });
    toast({ kind: "ok", text: done });
  };
  const disable = useAction(
    change("disable", { title: x.disableTitle(name), text: x.disableText, action: x.disable }, x.disabled),
  );
  const previous = m.previous_version ?? "";
  const rollback = useAction(
    change("rollback", { title: x.rollbackTitle(previous), text: x.rollbackText, action: x.rollback }, x.rolledBack),
  );
  const uninstall = useAction(
    change("uninstall", { title: x.uninstallTitle(name), text: x.uninstallText, action: x.uninstall }, x.uninstalled),
  );
  const removed = m.state === "uninstalled";
  const line = (about: string, button: React.ReactNode) => (
    <div className="spread">
      <p className="soft">{about}</p>
      {button}
    </div>
  );
  return (
    <Card title={x.manage}>
      <div className="stack">
        {previous &&
          !removed &&
          line(
            x.rollbackAbout(previous),
            <Button busy={rollback.busy} onClick={() => rollback.start()}>
              {x.rollback}
            </Button>,
          )}
        {["active", "degraded"].includes(m.state) &&
          line(
            x.disableAbout,
            <Button busy={disable.busy} onClick={() => disable.start()}>
              {x.disable}
            </Button>,
          )}
        {!removed &&
          line(
            x.uninstallAbout,
            <Button look="danger" busy={uninstall.busy} onClick={() => uninstall.start()}>
              {x.uninstall}
            </Button>,
          )}
        {removed &&
          line(
            x.eraseAbout,
            <Button look="danger" onClick={() => setErasing(true)}>
              {x.erase}
            </Button>,
          )}
      </div>
      {erasing && <EraseDialog id={m.id} name={name} onClose={() => setErasing(false)} />}
    </Card>
  );
}

function EraseDialog({ id, name, onClose }: { id: string; name: string; onClose: () => void }) {
  const { t } = useI18n();
  const x = t.modules;
  const form = useForm({
    initial: { confirm: "" },
    guard: false,
    check: (v): Record<string, string> => (v.confirm.trim() === id ? {} : { confirm: t.codes.errors.wrong_name }),
    submit: ({ confirm }) => api.eraseModule({ id, body: { confirm: confirm.trim() } }),
    async done() {
      toast({ kind: "ok", text: x.erased });
      await navigate("/modules");
    },
  });
  return (
    <Dialog title={x.eraseTitle(name)} onClose={onClose}>
      <Form form={form} action={x.erase} look="danger" always extra={<Button onClick={onClose}>{t.common.cancel}</Button>}>
        <p>{x.eraseText}</p>
        <TextField label={x.eraseType(id)} autoComplete="off" spellCheck={false} mono {...form.field("confirm")} />
      </Form>
    </Dialog>
  );
}
