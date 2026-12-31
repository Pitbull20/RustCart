import { useQuery } from "@tanstack/react-query";
import { Plus, Store } from "lucide-react";
import type { StoreView } from "../../api/client.gen";
import { storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Link } from "../../lib/router";
import { Badge, Tag, type Tone } from "../../ui/Bits";
import { LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";

const tones: Record<string, Tone> = { draft: "neutral", live: "good", maintenance: "warn", closed: "neutral" };
export function StoreStatus({ status }: { status: string }) {
  const { t } = useI18n();
  return <Badge tone={tones[status] ?? "neutral"}>{named(t.shop.stores.statuses, status)}</Badge>;
}

export default function StoreList() {
  const { t, f } = useI18n();
  const can = useCan();
  const stores = useQuery(storesQuery);
  const columns: Column<StoreView>[] = [
    {
      head: t.shop.stores.name,
      cell: (s) => (
        <span className="row">
          <Link to={`/stores/${s.id}`} className="strong">
            {s.name}
          </Link>
          <Tag>{s.code}</Tag>
        </span>
      ),
    },
    { head: t.shop.stores.domains, cell: (s) => s.domains[0] ?? <span className="soft">{t.shop.stores.noDomains}</span> },
    { head: t.shop.stores.language, cell: (s) => f.language(s.default_locale) },
    { head: t.shop.stores.currency, cell: (s) => s.default_currency },
    { head: t.shop.stores.status, cell: (s) => <StoreStatus status={s.status} /> },
  ];
  const create = can("store.write") && (
    <LinkButton look="main" icon={Plus} to="/stores/new">
      {t.shop.stores.create}
    </LinkButton>
  );
  return (
    <>
      <PageHeader title={t.shop.stores.title} intro={t.shop.stores.intro}>
        {stores.data?.length ? create : null}
      </PageHeader>
      <Card bare>
        <Loaded query={stores}>
          {(list) =>
            list.length ? (
              <Table label={t.shop.stores.title} rows={list} rowKey={(s) => s.id} columns={columns} />
            ) : (
              <Empty icon={Store} title={t.shop.stores.empty}>
                <p>{t.shop.stores.emptyText}</p>
                {create}
              </Empty>
            )
          }
        </Loaded>
      </Card>
    </>
  );
}
