import { useQuery } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import * as api from "../../api/client.gen";
import { rolesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { ask } from "../../ui/Dialog";
import { CheckField, TextField } from "../../ui/Field";
import { Card, Form, Loaded, NotFound, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { HistoryLink } from "../audit/HistoryLink";
import { EVERYTHING, roleName } from "./names";
import { PermissionPicker } from "./PermissionPicker";

/** Both a new role and an existing one. */
export default function RolePage({ params }: PageProps) {
  const { t } = useI18n();
  const roles = useQuery({ ...rolesQuery, enabled: params.id !== undefined });
  const back = { to: "/roles", label: t.team.roles.title };
  if (!params.id) {
    return (
      <>
        <PageHeader title={t.team.roles.create} back={back} />
        <RoleForm />
      </>
    );
  }
  return (
    <Loaded query={roles}>
      {(list) => {
        const role = list.find((r) => r.id === params.id);
        if (!role) return <NotFound />;
        return (
          <>
            <PageHeader title={roleName(role, t)} back={back}>
              <HistoryLink kind="role" id={role.id} />
              <DeleteRole role={role} />
            </PageHeader>
            <RoleForm role={role} />
          </>
        );
      }}
    </Loaded>
  );
}

function RoleForm({ role }: { role?: api.RoleView }) {
  const { t } = useI18n();
  const can = useCan();
  const editable = can("staff.write");
  const form = useForm({
    initial: { name: role?.name ?? "", permissions: role?.permissions ?? [] },
    required: ["name"],
    check: (v): Record<string, string> => (v.permissions.length ? {} : { permissions: t.team.roles.noneChosen }),
    submit: async (body) => {
      if (role) await api.updateRole({ id: role.id, body });
      else await api.createRole({ body });
    },
    async done() {
      toast({ kind: "ok", text: role ? t.team.roles.saved : t.team.roles.created });
      if (!role) await navigate("/roles");
    },
  });
  const permissions = form.field("permissions");
  const everything = permissions.value.includes(EVERYTHING);
  return (
    <Card>
      <fieldset disabled={!editable}>
        <Form form={form} action={role ? t.common.save : t.team.roles.create} always={!role}>
          {role && role.members > 0 && editable && <Callout tone="info">{t.team.roles.affects(role.members)}</Callout>}
          <TextField label={t.team.roles.name} hint={t.team.roles.nameHint} autoComplete="off" {...form.field("name")} />
          <CheckField
            label={<span className="strong">{t.team.roles.everything}</span>}
            hint={t.team.roles.everythingHint}
            value={everything}
            disabled={!can(EVERYTHING) && !everything}
            onChange={(on) => permissions.onChange(on ? [EVERYTHING] : [])}
          />
          {!everything && <PermissionPicker {...permissions} withModules disabled={!editable} />}
        </Form>
      </fieldset>
    </Card>
  );
}

function DeleteRole({ role }: { role: api.RoleView }) {
  const { t } = useI18n();
  const editable = useCan()("staff.write");
  const remove = useAction(async () => {
    const question = {
      title: t.team.roles.deleteTitle(roleName(role, t)),
      text: t.team.roles.deleteText,
      action: t.common.delete,
    };
    if (!(await ask({ ...question, danger: true }))) return;
    await api.deleteRole({ id: role.id });
    toast({ kind: "ok", text: t.team.roles.deleted });
    await navigate("/roles", { force: true });
  });
  // Said in advance rather than after a refusal.
  if (!editable || role.members > 0) return null;
  return (
    <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
      {t.common.delete}
    </Button>
  );
}
