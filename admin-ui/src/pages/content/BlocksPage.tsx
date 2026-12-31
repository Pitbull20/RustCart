import { useQuery } from "@tanstack/react-query";
import type { LayoutLine, PageKind } from "../../api/client.gen";
import { layoutsQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { Badge } from "../../ui/Bits";
import { Card, Loaded } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { useCatalog } from "../catalog/Catalog";
import { OfStore } from "./OfStore";

const KINDS: PageKind[] = ["home", "category", "product", "page", "search"];

export default function BlocksPage() {
  const { t } = useI18n();
  return (
    <OfStore title={t.content.blocks.title} intro={t.content.blocks.intro}>
      {(store) => <Layouts store={store.id} />}
    </OfStore>
  );
}
function Layouts({ store }: { store: string }) {
  const { t } = useI18n();
  const b = t.content.blocks;
  const { nameOf } = useCatalog();
  const layouts = useQuery(layoutsQuery(store));
  const columns: Column<LayoutLine>[] = [
    {
      head: b.where,
      cell: (x) => (
        <Link className="strong" to={`/blocks/${x.kind}?store=${store}${x.entity_id ? `&entity=${x.entity_id}` : ""}`}>
          {x.entity_id ? `${b.one[x.kind]}: ${nameOf(x.names)}` : b.kinds[x.kind]}
        </Link>
      ),
    },
    {
      head: b.state,
      cell: (x) => (
        <span className="row">
          <Badge tone={x.live ? "good" : "neutral"}>{x.live ? b.own : b.standard}</Badge>
          {x.has_draft && <Badge tone="warn">{b.hasDraft}</Badge>}
        </span>
      ),
    },
  ];
  return (
    <Card bare>
      <Loaded query={layouts}>
        {(all) => {
          const whole = KINDS.map(
            (kind) =>
              all.find((x) => x.kind === kind && !x.entity_id) ?? {
                kind,
                entity_id: null,
                names: {},
                has_draft: false,
                live: null,
              },
          );
          const rows = [...whole, ...all.filter((x) => x.entity_id)];
          return <Table label={b.title} rows={rows} rowKey={(x) => `${x.kind}/${x.entity_id}`} columns={columns} />;
        }}
      </Loaded>
    </Card>
  );
}
