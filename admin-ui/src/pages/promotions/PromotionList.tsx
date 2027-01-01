import { useQuery } from "@tanstack/react-query";
import { BadgePercent, Plus } from "lucide-react";
import type { Effect, PromotionRow } from "../../api/client.gen";
import { promotionsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Link } from "../../lib/router";
import { Badge, type Tone } from "../../ui/Bits";
import { LinkButton } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { stateOf } from "./draft";

const TONES: Record<ReturnType<typeof stateOf>, Tone> = {
  active: "good",
  notYet: "info",
  over: "neutral",
  draft: "neutral",
  archived: "neutral",
};

export default function PromotionList() {
  const { t, f } = useI18n();
  const p = t.sales.promotions;
  const editable = useCan()("promotion.write");
  const promotions = useQuery(promotionsQuery);
  const money = (all: Record<string, string>) => f.list(Object.entries(all).map(([c, a]) => f.money(a, c)));
  const gives = (e: Effect) => {
    if (e.kind === "percent") return p.percentOff(f.typed(e.percent));
    if (e.kind === "free") return p.freeOf(e.take, e.free);
    if (e.kind === "free_delivery") return p.kinds.free_delivery;
    return e.kind === "each" ? p.eachOff(money(e.amounts)) : p.amountOff(money(e.amounts));
  };
  const when = (x: PromotionRow) =>
    [x.starts_at && p.from(f.dateTime(x.starts_at)), x.ends_at && p.until(f.dateTime(x.ends_at))].filter(Boolean).join(" ") ||
    p.always;
  const state = (x: PromotionRow) => {
    const s = stateOf(x);
    return <Badge tone={TONES[s]}>{s === "over" ? p.over : s === "notYet" ? p.notYet : p.statuses[s]}</Badge>;
  };
  const columns: Column<PromotionRow>[] = [
    {
      head: p.title,
      cell: (x) => (
        <Link className="strong" to={`/promotions/${x.id}`}>
          {x.name}
        </Link>
      ),
    },
    { head: p.gives, cell: (x) => gives(x.effect) },
    {
      head: p.code,
      cell: (x) => <span className={x.requires_code ? undefined : "soft"}>{x.codes > 1 ? p.codes(x.codes) : x.code}</span>,
    },
    { head: p.when, cell: when },
    {
      head: p.used,
      end: true,
      cell: (x) => (x.limit_total ? `${f.number(x.used)} / ${f.number(x.limit_total)}` : f.number(x.used)),
    },
    { head: p.status, cell: state },
  ];
  const create = editable && (
    <LinkButton look="main" icon={Plus} to="/promotions/new">
      {p.create}
    </LinkButton>
  );
  return (
    <>
      <PageHeader title={p.title} intro={p.intro}>
        {promotions.data?.length ? create : null}
      </PageHeader>
      <Card bare>
        <Loaded query={promotions}>
          {(all) =>
            all.length ? (
              <Table label={p.title} rows={all} rowKey={(x) => x.id} columns={columns} />
            ) : (
              <Empty icon={BadgePercent} title={p.empty}>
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
