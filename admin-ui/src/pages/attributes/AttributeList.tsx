import { useQuery } from "@tanstack/react-query";
import { ListChecks, Plus } from "lucide-react";
import type { Attribute } from "../../api/client.gen";
import { attributesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { CatalogGate, useCatalog } from "../catalog/Catalog";
import { UsesLink } from "../catalog/UsedBy";

export default function AttributeList() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.catalog.attributes.title}>
      <List />
    </CatalogGate>
  );
}

function List() {
  const { t } = useI18n();
  const a = t.catalog.attributes;
  const { nameOf } = useCatalog();
  const editable = useCan()("catalog.write");
  const attributes = useQuery(attributesQuery);
  const yes = (on: boolean) => (on ? t.common.yes : <span className="soft">{t.common.no}</span>);
  const columns: Column<Attribute>[] = [
    {
      head: a.name,
      cell: (x) => (
        <span>
          <Link to={`/attributes/${x.id}`} className="strong">
            {nameOf(x.label)}
          </Link>
          {x.unit && <span className="soft">, {x.unit}</span>}
        </span>
      ),
    },
    { head: a.kind, cell: (x) => named(a.kinds, x.kind) },
    { head: a.inFilters, cell: (x) => yes(x.filterable) },
    { head: a.inComparison, cell: (x) => yes(x.comparable) },
    { head: t.catalog.options.usedBy, cell: (x) => <UsesLink id={x.id} count={x.products} /> },
  ];
  const create = editable && (
    <LinkButton look="main" icon={Plus} to="/attributes/new">
      {a.create}
    </LinkButton>
  );
  return (
    <>
      <PageHeader title={a.title} intro={a.intro}>
        {attributes.data?.length ? create : null}
      </PageHeader>
      <Card bare>
        <Loaded query={attributes}>
          {(list) =>
            list.length ? (
              <Table label={a.title} rows={list} rowKey={(x) => x.id} columns={columns} />
            ) : (
              <Empty icon={ListChecks} title={a.empty}>
                <p>{a.emptyText}</p>
                {create}
              </Empty>
            )
          }
        </Loaded>
      </Card>
    </>
  );
}
