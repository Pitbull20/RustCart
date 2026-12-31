import { useQuery } from "@tanstack/react-query";
import * as api from "../../api/client.gen";
import { Cancelled } from "../../api/http";
import { settingsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { type Messages, useI18n } from "../../i18n";
import { ask } from "../../ui/Dialog";
import { CheckField, TextField } from "../../ui/Field";
import { Card, Form, Loaded, PageHeader } from "../../ui/Page";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { BackupSchedule } from "./BackupSchedule";

export default function SettingsPage() {
  const { t } = useI18n();
  const s = t.system.settings;
  return (
    <>
      <PageHeader title={s.title} intro={s.intro} />
      <div className="stack">
        <Group namespace="core.security" title={s.security}>
          {(view) => <Security view={view} />}
        </Group>
        <Group namespace="core.backup" title={s.backup} about={s.backupAbout}>
          {(view) => <Backup view={view} />}
        </Group>
        <Group namespace="core.audit" title={s.audit}>
          {(view) => <Audit view={view} />}
        </Group>
      </div>
    </>
  );
}

interface GroupProps {
  namespace: string;
  title: string;
  about?: string;
  children: (view: api.SettingsView) => React.ReactNode;
}
function Group({ namespace, title, about, children }: GroupProps) {
  const query = useQuery(settingsQuery(namespace));
  const editable = useCan()("system.manage");
  return (
    <Card title={title} about={about} actions={<HistoryLink kind="setting" id={namespace} />}>
      <fieldset disabled={!editable}>
        <Loaded query={query}>{children}</Loaded>
      </fieldset>
    </Card>
  );
}

type Values = Record<string, unknown>;
const put = (namespace: string) => (values: Values, version: number) => api.putSettings({ namespace, body: { values, version } });
const queryOf = (namespace: string) => ({
  queryKey: settingsQuery(namespace).queryKey,
  queryFn: ({ signal }: { signal: AbortSignal }) => api.getSettings({ namespace }, signal),
});
/** Typed as text: a half-typed number is not a number yet. */
const whole = (text: string, from: number, to: number) => /^\d+$/.test(text.trim()) && Number(text) >= from && Number(text) <= to;
const plain = (t: Messages) => (_: string, v: unknown) =>
  typeof v === "boolean" ? (v ? t.common.yes : t.common.no) : String(v) || t.common.none;

function Security({ view }: { view: api.SettingsView }) {
  const { t } = useI18n();
  const s = t.system.settings;
  const save = put("core.security");
  const { form, stale } = useVersionedForm({
    view,
    saved: s.saved,
    query: queryOf("core.security"),
    read: (v) => ({ mfa_required: v.effective.mfa_required !== false }),
    async save(edits, version) {
      const question = { title: s.mfaOffTitle, text: s.mfaOffText, action: s.mfaOffAction, danger: true };
      if (edits.mfa_required === false && !(await ask(question))) throw new Cancelled();
      await save(edits, version);
    },
  });
  return (
    <Form form={form} action={t.common.save}>
      <CheckField label={s.mfaRequired} hint={s.mfaRequiredHint} {...form.field("mfa_required")} />
      <StaleNotice stale={stale} label={() => s.mfaRequired} show={plain(t)} />
    </Form>
  );
}

function Backup({ view }: { view: api.SettingsView }) {
  const { t } = useI18n();
  const s = t.system.settings;
  const save = put("core.backup");
  const { form, stale } = useVersionedForm({
    view,
    saved: s.saved,
    query: queryOf("core.backup"),
    read: (v) => ({ schedule: String(v.effective.schedule ?? ""), keep: String(v.effective.keep ?? "") }),
    check: (v): Record<string, string> => (whole(v.keep, 1, 365) ? {} : { keep: s.range(1, 365) }),
    save: ({ schedule, keep }, version) =>
      save(
        { ...(schedule !== undefined && { schedule: schedule.trim() }), ...(keep !== undefined && { keep: Number(keep) }) },
        version,
      ),
  });
  const schedule = form.field("schedule");
  return (
    <Form form={form} action={t.common.save}>
      <BackupSchedule {...schedule} error={schedule.error && s.badCron} />
      <TextField label={s.keep} hint={s.keepHint} inputMode="numeric" autoComplete="off" {...form.field("keep")} />
      <StaleNotice stale={stale} label={(k) => ({ schedule: s.when, keep: s.keep })[k]} show={plain(t)} />
    </Form>
  );
}

function Audit({ view }: { view: api.SettingsView }) {
  const { t } = useI18n();
  const s = t.system.settings;
  const save = put("core.audit");
  const { form, stale } = useVersionedForm({
    view,
    saved: s.saved,
    query: queryOf("core.audit"),
    read: (v) => ({ keep_days: String(v.effective.keep_days ?? "") }),
    check: (v): Record<string, string> => (whole(v.keep_days, 30, 3650) ? {} : { keep_days: s.range(30, 3650) }),
    save: ({ keep_days }, version) => save({ keep_days: Number(keep_days) }, version),
  });
  return (
    <Form form={form} action={t.common.save}>
      <TextField label={s.keepDays} hint={s.keepDaysHint} inputMode="numeric" autoComplete="off" {...form.field("keep_days")} />
      <StaleNotice stale={stale} label={() => s.keepDays} show={plain(t)} />
    </Form>
  );
}
