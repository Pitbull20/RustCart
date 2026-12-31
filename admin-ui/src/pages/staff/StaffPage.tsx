import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { staffQuery } from "../../api/queries";
import { useCan, useMe } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { changed } from "../../lib/same";
import { CopyField } from "../../ui/Bits";
import { Button, LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { ask, Dialog } from "../../ui/Dialog";
import { CheckField, TextField } from "../../ui/Field";
import { Card, Form, Loaded, NotFound, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { HistoryLink } from "../audit/HistoryLink";
import { checkGrants, GrantsEditor } from "./GrantsEditor";
import { StaffStatus } from "./StaffList";

export default function StaffPage({ params }: PageProps) {
  const { t } = useI18n();
  const staff = useQuery(staffQuery);
  return (
    <Loaded query={staff}>
      {(list) => {
        const person = list.find((s) => s.id === params.id);
        if (!person) return <NotFound />;
        return (
          <>
            <PageHeader title={person.name} intro={person.email} back={{ to: "/staff", label: t.team.staff.title }}>
              <StaffStatus status={person.status} />
              <HistoryLink kind="staff" id={person.id} />
            </PageHeader>
            <div className="stack">
              <Details person={person} />
              <Access person={person} />
            </div>
          </>
        );
      }}
    </Loaded>
  );
}

function Details({ person }: { person: api.StaffView }) {
  const { t } = useI18n();
  const editable = useCan()("staff.write");
  const form = useForm({
    initial: { name: person.name, grants: person.grants },
    required: ["name"],
    check: (v) => checkGrants(v.grants, t),
    submit: (v, base) => api.updateStaff({ id: person.id, body: changed(v, base) }),
    done: () => toast({ kind: "ok", text: t.team.staff.saved }),
  });
  return (
    <Card>
      <fieldset disabled={!editable}>
        <Form form={form} action={t.common.save}>
          <TextField label={t.team.staff.name} autoComplete="off" {...form.field("name")} />
          <GrantsEditor {...form.field("grants")} errorOf={form.error} />
        </Form>
      </fieldset>
    </Card>
  );
}

function Access({ person }: { person: api.StaffView }) {
  const { t } = useI18n();
  const me = useMe();
  const editable = useCan()("staff.write");
  const [resetting, setResetting] = useState(false);
  const off = person.status === "disabled";
  const toggle = useAction(async () => {
    const question = {
      title: t.team.staff.disableTitle(person.name),
      text: t.team.staff.disableText,
      action: t.team.staff.disable,
    };
    if (!off && !(await ask({ ...question, danger: true }))) return;
    await api.updateStaff({ id: person.id, body: { disabled: !off } });
    toast({ kind: "ok", text: off ? t.team.staff.enabled : t.team.staff.disabled });
  });
  if (person.id === me.id) {
    return (
      <Card title={t.team.staff.access}>
        <div className="spread">
          <p>{t.team.staff.self}</p>
          <LinkButton to="/profile">{t.shell.profile}</LinkButton>
        </div>
      </Card>
    );
  }
  if (!editable) return null;
  return (
    <Card title={t.team.staff.access}>
      <div className="stack">
        {!off && (
          <div className="spread">
            <p className="soft">{person.status === "invited" ? t.team.staff.resetInvitedAbout : t.team.staff.resetAbout}</p>
            <Button onClick={() => setResetting(true)}>{t.team.staff.reset}</Button>
          </div>
        )}
        <div className="spread">
          <p className="soft">{t.team.staff.disableAbout}</p>
          <Button look={off ? undefined : "danger"} busy={toggle.busy} onClick={() => toggle.start()}>
            {off ? t.team.staff.enable : t.team.staff.disable}
          </Button>
        </div>
      </div>
      {resetting && <ResetDialog person={person} onClose={() => setResetting(false)} />}
    </Card>
  );
}

function ResetDialog({ person, onClose }: { person: api.StaffView; onClose: () => void }) {
  const { t } = useI18n();
  const [link, setLink] = useState("");
  const form = useForm({
    initial: { drop_mfa: false },
    guard: false,
    submit: (body) => api.resetAccess({ id: person.id, body }),
    done: (r) => setLink(r.link),
  });
  return (
    <Dialog title={link ? t.team.staff.resetReady : t.team.staff.resetTitle} onClose={onClose}>
      {link ? (
        <div className="stack">
          <CopyField label={t.team.staff.linkLabel} value={link} />
          <Callout tone="info">{t.team.staff.linkHint}</Callout>
          <div>
            <Button onClick={onClose}>{t.common.done}</Button>
          </div>
        </div>
      ) : (
        <Form form={form} action={t.team.staff.reset} always>
          <p>{person.status === "invited" ? t.team.staff.resetInvitedAbout : t.team.staff.resetAbout}</p>
          {person.mfa && <CheckField label={t.team.staff.dropMfa} hint={t.team.staff.dropMfaHint} {...form.field("drop_mfa")} />}
        </Form>
      )}
    </Dialog>
  );
}
