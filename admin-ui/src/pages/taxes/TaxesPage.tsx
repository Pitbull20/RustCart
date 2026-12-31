import { useQuery } from "@tanstack/react-query";
import { Percent, Plus } from "lucide-react";
import { useState } from "react";
import type * as api from "../../api/client.gen";
import { taxesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Badge } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { type Column, RowButton, Table } from "../../ui/Table";
import { ClassDialog } from "./ClassDialog";
import { PricesCard } from "./PricesCard";
import { RateDialog } from "./RateDialog";

export default function TaxesPage() {
  const { t } = useI18n();
  const x = t.shop.taxes;
  const editable = useCan()("tax.write");
  const taxes = useQuery(taxesQuery);
  return (
    <>
      <PageHeader title={x.title} intro={x.intro} />
      <Loaded query={taxes}>
        {(data) => (
          <ReadOnly value={!editable}>
            <div className="stack">
              <Rates taxes={data} editable={editable} />
              <Classes taxes={data} editable={editable} />
              {data.prices.length > 0 && <PricesCard prices={data.prices} />}
            </div>
          </ReadOnly>
        )}
      </Loaded>
    </>
  );
}

interface PartProps {
  taxes: api.Taxes;
  editable: boolean;
}

function Rates({ taxes, editable }: PartProps) {
  const { t, f } = useI18n();
  const x = t.shop.taxes;
  const [open, setOpen] = useState<api.TaxRate | "new" | null>(null);
  const classNames = (ids: string[]) => taxes.classes.filter((c) => ids.includes(c.id)).map((c) => c.name);
  const columns: Column<api.TaxRate>[] = [
    {
      head: x.name,
      cell: (r) =>
        editable ? <RowButton onClick={() => setOpen(r)}>{r.name}</RowButton> : <span className="strong">{r.name}</span>,
    },
    { head: x.country, cell: (r) => f.country(r.country) },
    { head: x.percent, cell: (r) => f.typed(r.percent), end: true },
    { head: x.classes, cell: (r) => classNames(r.classes).join(", ") || <span className="soft">{t.common.none}</span> },
  ];
  const create = editable && (
    <Button look={taxes.rates.length ? undefined : "main"} icon={Plus} onClick={() => setOpen("new")}>
      {x.add}
    </Button>
  );
  return (
    <Card title={x.rates} about={taxes.rates.length ? x.ratesAbout : undefined} actions={taxes.rates.length ? create : null} bare>
      {taxes.rates.length ? (
        <Table label={x.rates} rows={taxes.rates} rowKey={(r) => r.id} columns={columns} />
      ) : (
        <Empty icon={Percent} title={x.empty}>
          <p>{x.emptyText}</p>
          {create}
        </Empty>
      )}
      {open && <RateDialog rate={open === "new" ? null : open} classes={taxes.classes} onClose={() => setOpen(null)} />}
    </Card>
  );
}

function Classes({ taxes, editable }: PartProps) {
  const { t, f } = useI18n();
  const x = t.shop.taxes;
  const [open, setOpen] = useState<api.TaxClass | "new" | null>(null);
  // The server puts the standard one first.
  const standard = taxes.classes[0]?.id;
  const ratesOf = (id: string) => taxes.rates.filter((r) => r.classes.includes(id));
  const columns: Column<api.TaxClass>[] = [
    {
      head: x.name,
      cell: (c) => (
        <span className="row">
          {editable ? <RowButton onClick={() => setOpen(c)}>{c.name}</RowButton> : <span className="strong">{c.name}</span>}
          {c.id === standard && <Badge tone="neutral">{x.standard}</Badge>}
        </span>
      ),
    },
    {
      head: x.classRates,
      cell: (c) =>
        ratesOf(c.id)
          .map((r) => `${r.name} (${f.country(r.country)})`)
          .join(", ") || <span className="soft">{t.common.none}</span>,
    },
  ];
  return (
    <Card
      title={x.classesTitle}
      about={x.classesAbout}
      actions={
        editable && (
          <Button icon={Plus} onClick={() => setOpen("new")}>
            {x.addClass}
          </Button>
        )
      }
      bare
    >
      <Table label={x.classesTitle} rows={taxes.classes} rowKey={(c) => c.id} columns={columns} />
      {open && (
        <ClassDialog
          entry={open === "new" ? null : open}
          standard={open !== "new" && open.id === standard}
          onClose={() => setOpen(null)}
        />
      )}
    </Card>
  );
}
