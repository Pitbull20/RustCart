import { useQuery } from "@tanstack/react-query";
import { UserPlus } from "lucide-react";
import type { RoleGrant, StaffView } from "../../api/client.gen";
import { rolesQuery, staffQuery, storesQuery } from "../../api/queries";
import { useCan, useMe } from "../../app/access";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { Badge, type Tone } from "../../ui/Bits";
import { LinkButton } from "../../ui/Button";
import { Card, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { roleName } from "../roles/names";

const tones: Record<string, Tone> = { invited: "info", active: "good", disabled: "neutral" };
export function StaffStatus({ status }: { status: string }) {
  const { t } = useI18n();
  return <Badge tone={tones[status] ?? "neutral"}>{named(t.team.staff.statuses, status)}</Badge>;
}

export default function StaffList() {
  const { t } = useI18n();
  const me = useMe();
  const can = useCan();
  const staff = useQuery(staffQuery);
  const roles = useQuery(rolesQuery);
  const stores = useQuery({ ...storesQuery, enabled: can("store.read") });

  const grant = (g: RoleGrant) => {
    const role = roleName(
      roles.data?.find((r) => r.id === g.role_id),
      t,
    );
    if (g.store_id) return `${role} (${stores.data?.find((s) => s.id === g.store_id)?.name ?? t.common.unknownStore})`;
    return g.vendor_id ? `${role} (${t.team.staff.vendorOnly})` : role;
  };
  const columns: Column<StaffView>[] = [
    {
      head: t.team.staff.person,
      cell: (s) => (
        <>
          <Link to={`/staff/${s.id}`} className="strong">
            {s.name}
          </Link>
          {s.id === me.id && <span className="soft"> ({t.team.staff.you})</span>}
          <div className="small soft">{s.email}</div>
        </>
      ),
    },
    {
      head: t.team.staff.roles,
      cell: (s) =>
        s.grants.length ? (
          <ul>
            {s.grants.map((g) => (
              <li key={`${g.role_id}${g.store_id}${g.vendor_id}`}>{grant(g)}</li>
            ))}
          </ul>
        ) : (
          <span className="soft">{t.team.staff.noRoles}</span>
        ),
    },
    { head: t.team.staff.status, cell: (s) => <StaffStatus status={s.status} /> },
    { head: t.team.staff.mfa, cell: (s) => (s.mfa ? t.common.yes : t.common.no) },
  ];
  return (
    <>
      <PageHeader title={t.team.staff.title} intro={t.team.staff.intro}>
        {can("staff.write") && (
          <LinkButton look="main" icon={UserPlus} to="/staff/new">
            {t.team.staff.invite}
          </LinkButton>
        )}
      </PageHeader>
      <Card bare>
        <Loaded query={staff}>
          {(list) => <Table label={t.team.staff.title} rows={list} rowKey={(s) => s.id} columns={columns} />}
        </Loaded>
      </Card>
    </>
  );
}
