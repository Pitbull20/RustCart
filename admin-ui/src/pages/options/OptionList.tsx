import { useQuery } from "@tanstack/react-query";
import { Plus, Ruler } from "lucide-react";
import type { OptionType } from "../../api/client.gen";
import { optionsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { CatalogGate, useCatalog } from "../catalog/Catalog";
import { UsesLink } from "../catalog/UsedBy";

export default function OptionList() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.catalog.options.title}>
      <List />
    </CatalogGate>
  );
}

const PREVIEW = 6;
function List() {
  const { t } = useI18n();
  const o = t.catalog.options;
  const { nameOf } = useCatalog();
  const editable = useCan()("catalog.write");
  const options = useQuery(optionsQuery);
  const columns: Column<OptionType>[] = [
    {
      head: o.name,
      cell: (x) => (
        <Link to={`/options/${x.id}`} className="strong">
          {nameOf(x.label)}
        </Link>
      ),
    },
    {
      head: o.values,
      cell: (x) => (
        <>
          {x.values
            .slice(0, PREVIEW)
            .map((v) => nameOf(v.label))
            .join(", ")}
          {x.values.length > PREVIEW && <span className="soft"> … {o.valueCount(x.values.length)}</span>}
        </>
      ),
    },
    { head: o.display, cell: (x) => named(o.displays, x.display) },
    { head: o.usedBy, cell: (x) => <UsesLink id={x.id} count={x.products} /> },
  ];
  const create = editable && (
    <LinkButton look="main" icon={Plus} to="/options/new">
      {o.create}
    </LinkButton>
  );
  return (
    <>
      <PageHeader title={o.title} intro={o.intro}>
        {options.data?.length ? create : null}
      </PageHeader>
      <Card bare>
        <Loaded query={options}>
          {(list) =>
            list.length ? (
              <Table label={o.title} rows={list} rowKey={(x) => x.id} columns={columns} />
            ) : (
              <Empty icon={Ruler} title={o.empty}>
                <p>{o.emptyText}</p>
                {create}
              </Empty>
            )
          }
        </Loaded>
      </Card>
    </>
  );
}
