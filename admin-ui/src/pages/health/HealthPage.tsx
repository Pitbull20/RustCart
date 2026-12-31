import { useQuery } from "@tanstack/react-query";
import * as api from "../../api/client.gen";
import { healthQuery, modulesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { type Messages, useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { useNow } from "../../lib/time";
import { Ago, Badge, Facts, Tag, type Tone } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { ask } from "../../ui/Dialog";
import { Card, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { toast } from "../../ui/Toasts";
import { ModuleStatus } from "../modules/ModuleStatus";
import { moduleName } from "../modules/manifest";
import css from "./HealthPage.module.css";

const STUCK_AFTER = 60;
/** Longer than a week, so that weekly backups do not look late. */
const BACKUP_IS_OLD = 8 * 86_400_000;

/** `store.updated → module:acme.x` is a delivery of an event, anything else is a task. */
export function workName(what: string, t: Messages): string {
  const [kind = "", who] = what.split(" → ");
  return who ? t.system.health.event(kind, who.replace(/^module:/, "")) : named(t.codes.work, kind);
}

export default function HealthPage() {
  const { t, f } = useI18n();
  const h = t.system.health;
  const health = useQuery(healthQuery);
  const now = useNow(5_000);
  return (
    <>
      <PageHeader title={h.title} intro={h.intro}>
        {health.dataUpdatedAt > 0 && (
          <span className="small soft">{h.updated(f.ago(new Date(Math.min(health.dataUpdatedAt, now)), now))}</span>
        )}
      </PageHeader>
      <div className="stack">
        <Loaded query={health}>{(data) => <Report data={data} />}</Loaded>
      </div>
    </>
  );
}

function Report({ data }: { data: api.Health }) {
  const { t, f, lang } = useI18n();
  const h = t.system.health;
  const can = useCan();
  const modules = useQuery({ ...modulesQuery, enabled: can("module.read") });
  const nameOf = (id: string) => {
    const m = modules.data?.find((x) => x.id === id);
    return m ? moduleName(m, lang) : id;
  };
  const schedules: Column<api.ScheduleView>[] = [
    {
      head: h.task,
      cell: (s) => (s.module_id ? h.ofModule(s.kind, nameOf(s.module_id)) : named(t.codes.work, s.kind)),
    },
    { head: h.next, cell: (s) => f.dateTime(s.next_run_at) },
    { head: h.last, cell: (s) => (s.last_run_at ? <Ago at={s.last_run_at} /> : t.common.never) },
    { head: h.cron, cell: (s) => <Tag>{s.cron}</Tag> },
  ];
  return (
    <>
      <Summary data={data} nameOf={nameOf} />
      <Card title={h.queue}>
        <dl className={css.numbers}>
          <div>
            <dt>{h.jobs}</dt>
            <dd>{f.number(data.jobs_waiting)}</dd>
          </div>
          <div>
            <dt>{h.events}</dt>
            <dd>{f.number(data.events_waiting)}</dd>
          </div>
          <div>
            <dt>{h.oldest}</dt>
            <dd>{data.oldest_wait > 0 ? f.duration(data.oldest_wait) : "—"}</dd>
          </div>
        </dl>
      </Card>
      <FailedWork failed={data.failed} />
      <Backup backup={data.last_backup} />
      <Card title={h.modules}>
        {data.modules.length ? (
          <ul className="stack">
            {data.modules.map((m) => (
              <li key={m.id} className="stack-s">
                <div className="spread">
                  {can("module.read") ? <Link to={`/modules/${m.id}`}>{nameOf(m.id)}</Link> : nameOf(m.id)}
                  <ModuleStatus state={m.state} />
                </div>
                {m.last_error && <code className={css.error}>{m.last_error}</code>}
              </li>
            ))}
          </ul>
        ) : (
          <p className="soft">{h.noModules}</p>
        )}
      </Card>
      <Card title={h.schedule} bare>
        <Table label={h.schedule} rows={data.schedules} rowKey={(s) => `${s.module_id}:${s.kind}`} columns={schedules} />
      </Card>
    </>
  );
}

/** One glance is enough to know whether anything has to be done. */
function Summary({ data, nameOf }: { data: api.Health; nameOf: (id: string) => string }) {
  const { t, f } = useI18n();
  const h = t.system.health;
  const now = useNow(60_000);
  const broken = data.modules.filter((m) => m.state === "degraded").map((m) => nameOf(m.id));
  const backup = data.last_backup;
  const troubles = [
    data.oldest_wait > STUCK_AFTER && h.stuck(f.duration(data.oldest_wait)),
    data.failed.length > 0 && h.failedCount(data.failed.length),
    broken.length > 0 && h.moduleTrouble(f.list(broken)),
    backup?.status === "failed" && h.backupFailed,
    backup?.status === "done" &&
      now - Date.parse(backup.started_at) > BACKUP_IS_OLD &&
      h.backupOld(f.ago(backup.started_at, now)),
  ].filter((x) => x !== false);
  return (
    <div role="status">
      {troubles.length ? (
        <Callout tone="warn" title={h.troubleTitle}>
          <ul>
            {troubles.map((x) => (
              <li key={x}>{x}</li>
            ))}
          </ul>
        </Callout>
      ) : (
        <Callout tone="good" title={h.okTitle}>
          {h.okText}
        </Callout>
      )}
    </div>
  );
}

function FailedWork({ failed }: { failed: api.Failed[] }) {
  const { t } = useI18n();
  const h = t.system.health;
  const can = useCan();
  const columns: Column<api.Failed>[] = [
    { head: h.what, cell: (x) => <span className="strong">{workName(x.what, t)}</span> },
    { head: h.error, cell: (x) => (x.error ? <code className={css.error}>{x.error}</code> : "—") },
    { head: h.attempts, cell: (x) => x.attempts },
    { head: h.when, cell: (x) => (x.at ? <Ago at={x.at} /> : "—") },
    { head: t.common.actions, actions: true, cell: (x) => can("system.manage") && <Resolve work={x} /> },
  ];
  return (
    <Card title={h.failed} about={failed.length ? h.failedAbout : undefined} bare={failed.length > 0}>
      {failed.length ? (
        <Table label={h.failed} rows={failed} rowKey={(x) => x.id} columns={columns} />
      ) : (
        <p className="soft">{h.noFailed}</p>
      )}
    </Card>
  );
}
function Resolve({ work }: { work: api.Failed }) {
  const { t } = useI18n();
  const h = t.system.health;
  const retry = useAction(() => api.resolveFailed({ body: { id: work.id, retry: true } }), h.retried);
  const drop = useAction(async () => {
    if (!(await ask({ title: h.dropTitle, text: h.dropText, action: h.drop, danger: true }))) return;
    await api.resolveFailed({ body: { id: work.id, retry: false } });
    toast({ kind: "ok", text: h.dropped });
  });
  return (
    <span className="row">
      <Button busy={retry.busy} onClick={() => retry.start()}>
        {h.retry}
      </Button>
      <Button look="danger" busy={drop.busy} onClick={() => drop.start()}>
        {h.drop}
      </Button>
    </span>
  );
}

const backupTones: Record<string, Tone> = { running: "info", done: "good", failed: "bad" };
function Backup({ backup }: { backup: api.Health["last_backup"] }) {
  const { t, f } = useI18n();
  const h = t.system.health;
  if (!backup) {
    return (
      <Card title={h.backup}>
        <p className="soft">{h.noBackup}</p>
      </Card>
    );
  }
  return (
    <Card
      title={h.backup}
      actions={<Badge tone={backupTones[backup.status] ?? "neutral"}>{named(h.backupStatuses, backup.status)}</Badge>}
    >
      <div className="stack">
        <Facts
          rows={[
            [h.started, f.dateTime(backup.started_at)],
            [h.size, backup.bytes != null && f.bytes(backup.bytes)],
            [h.verified, backup.verified_at ? f.dateTime(backup.verified_at) : h.notVerified],
          ]}
        />
        {backup.error && <code className={css.error}>{backup.error}</code>}
      </div>
    </Card>
  );
}
