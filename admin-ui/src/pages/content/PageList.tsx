import { useQuery } from "@tanstack/react-query";
import { FileText, Plus } from "lucide-react";
import type { PageLine } from "../../api/client.gen";
import { pagesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { Badge } from "../../ui/Bits";
import { LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { CatalogGate, useCatalog } from "../catalog/Catalog";

export default function PageList() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.content.pages.title}>
      <List />
    </CatalogGate>
  );
}

function List() {
  const { t, f } = useI18n();
  const p = t.content.pages;
  const { nameOf } = useCatalog();
  const editable = useCan()("content.write");
  const pages = useQuery(pagesQuery);
  const create = editable && (
    <LinkButton look="main" icon={Plus} to="/pages/new">
      {p.create}
    </LinkButton>
  );
  const columns: Column<PageLine>[] = [
    {
      head: p.name,
      cell: (x) => (
        <Link className="strong" to={`/pages/${x.id}`}>
          {nameOf(x.titles)}
        </Link>
      ),
    },
    {
      head: p.status,
      cell: (x) => (
        <Badge tone={x.status === "published" ? "good" : "neutral"}>{x.status === "published" ? p.published : p.draft}</Badge>
      ),
    },
    { head: p.changed, cell: (x) => f.date(x.updated_at) },
  ];
  return (
    <>
      <PageHeader title={p.title} intro={p.intro}>
        {pages.data?.length ? create : null}
      </PageHeader>
      <Card bare>
        <Loaded query={pages}>
          {(all) =>
            all.length ? (
              <Table label={p.title} rows={all} rowKey={(x) => x.id} columns={columns} />
            ) : (
              <Empty icon={FileText} title={p.empty}>
                <p>{p.emptyText}</p>
                {create}
              </Empty>
            )
          }
        </Loaded>
      </Card>
    </>
  );
}
