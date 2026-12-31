import { useQuery } from "@tanstack/react-query";
import { Plus, ShieldCheck } from "lucide-react";
import type { RoleView } from "../../api/client.gen";
import { rolesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { EVERYTHING, roleName } from "./names";

export default function RoleList() {
  const { t } = useI18n();
  const can = useCan();
  const roles = useQuery(rolesQuery);
  const columns: Column<RoleView>[] = [
    {
      head: t.team.roles.name,
      cell: (r) => (
        <Link to={`/roles/${r.id}`} className="strong">
          {roleName(r, t)}
        </Link>
      ),
    },
    {
      head: t.team.roles.rights,
      cell: (r) => (r.permissions.includes(EVERYTHING) ? t.team.roles.everything : t.team.roles.rightCount(r.permissions.length)),
    },
    { head: t.team.roles.memberCount, cell: (r) => (r.members ? t.team.roles.members(r.members) : t.common.none) },
  ];
  return (
    <>
      <PageHeader title={t.team.roles.title} intro={t.team.roles.intro}>
        {can("staff.write") && (
          <LinkButton look="main" icon={Plus} to="/roles/new">
            {t.team.roles.create}
          </LinkButton>
        )}
      </PageHeader>
      <Card bare>
        <Loaded query={roles}>
          {(list) =>
            list.length ? (
              <Table label={t.team.roles.title} rows={list} rowKey={(r) => r.id} columns={columns} />
            ) : (
              <Empty icon={ShieldCheck} title={t.team.roles.empty} />
            )
          }
        </Loaded>
      </Card>
    </>
  );
}
