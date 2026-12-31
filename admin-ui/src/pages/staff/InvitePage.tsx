import { useState } from "react";
import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { CopyField } from "../../ui/Bits";
import { Button, LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { TextField } from "../../ui/Field";
import { Card, Form, PageHeader } from "../../ui/Page";
import { checkGrants, GrantsEditor } from "./GrantsEditor";

export default function InvitePage() {
  const { t } = useI18n();
  const [invited, setInvited] = useState<api.Invited | null>(null);
  const back = { to: "/staff", label: t.team.staff.title };
  if (invited) {
    return (
      <>
        <PageHeader key="ready" title={t.team.staff.invitedTitle} back={back} />
        <Card>
          <div className="stack">
            <CopyField label={t.team.staff.linkLabel} value={invited.link} />
            <Callout tone="info">{t.team.staff.linkHint}</Callout>
            <div className="row">
              <LinkButton to="/staff">{t.team.staff.toList}</LinkButton>
              <Button look="quiet" onClick={() => setInvited(null)}>
                {t.team.staff.inviteAnother}
              </Button>
            </div>
          </div>
        </Card>
      </>
    );
  }
  return (
    <>
      <PageHeader title={t.team.staff.inviteTitle} intro={t.team.staff.inviteIntro} back={back} />
      <InviteForm onDone={setInvited} />
    </>
  );
}

function InviteForm({ onDone }: { onDone: (i: api.Invited) => void }) {
  const { t } = useI18n();
  const form = useForm({
    initial: { name: "", email: "", grants: [{ role_id: "", store_id: null, vendor_id: null }] as api.RoleGrant[] },
    required: ["name", "email"],
    check: (v) => checkGrants(v.grants, t),
    submit: (body) => api.inviteStaff({ body }),
    done: onDone,
  });
  return (
    <Card>
      <Form form={form} action={t.team.staff.createInvite} always>
        <TextField label={t.team.staff.name} autoComplete="off" {...form.field("name")} />
        <TextField
          type="email"
          label={t.team.staff.email}
          hint={t.team.staff.emailHint}
          autoComplete="off"
          spellCheck={false}
          {...form.field("email")}
        />
        <GrantsEditor {...form.field("grants")} errorOf={form.error} />
      </Form>
    </Card>
  );
}
