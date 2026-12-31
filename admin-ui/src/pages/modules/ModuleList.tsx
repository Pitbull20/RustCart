import { useQuery } from "@tanstack/react-query";
import { Blocks, Plus } from "lucide-react";
import type { ModuleView } from "../../api/client.gen";
import { modulesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { localized, useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { Tag } from "../../ui/Bits";
import { LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { ModuleStatus } from "./ModuleStatus";
import { manifestOf, moduleName } from "./manifest";

export default function ModuleList() {
  const { t, lang } = useI18n();
  const can = useCan();
  const modules = useQuery(modulesQuery);
  const columns: Column<ModuleView>[] = [
    {
      head: t.modules.title,
      cell: (m) => (
        <>
          <span className="row">
            <Link to={`/modules/${m.id}`} className="strong">
              {moduleName(m, lang)}
            </Link>
            <Tag>{m.id}</Tag>
          </span>
          <p className="small soft">{localized(manifestOf(m).description, lang)}</p>
        </>
      ),
    },
    { head: t.modules.version, cell: (m) => m.version },
    { head: t.modules.signature, cell: (m) => (m.signed ? t.modules.signed : t.modules.unsigned) },
    { head: t.team.staff.status, cell: (m) => <ModuleStatus state={m.state} /> },
  ];
  const table = (rows: ModuleView[], label: string) => <Table label={label} rows={rows} rowKey={(m) => m.id} columns={columns} />;
  const install = can("module.manage") && (
    <LinkButton look="main" icon={Plus} to="/modules/install">
      {t.modules.install}
    </LinkButton>
  );
  return (
    <>
      <PageHeader title={t.modules.title} intro={t.modules.intro}>
        {modules.data?.length ? install : null}
      </PageHeader>
      <Loaded query={modules}>
        {(list) => {
          const here = list.filter((m) => m.state !== "uninstalled");
          const removed = list.filter((m) => m.state === "uninstalled");
          if (!list.length) {
            return (
              <Card>
                <Empty icon={Blocks} title={t.modules.empty}>
                  <p>{t.modules.emptyText}</p>
                  {install}
                </Empty>
              </Card>
            );
          }
          return (
            <div className="stack">
              {here.length > 0 && <Card bare>{table(here, t.modules.title)}</Card>}
              {removed.length > 0 && (
                <Card title={t.modules.removedTitle} bare>
                  {table(removed, t.modules.removedTitle)}
                </Card>
              )}
            </div>
          );
        }}
      </Loaded>
    </>
  );
}
