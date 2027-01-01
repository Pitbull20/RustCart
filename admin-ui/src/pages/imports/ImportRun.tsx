import { useQuery } from "@tanstack/react-query";
import * as api from "../../api/client.gen";
import { importQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { navigate } from "../../lib/router";
import { Facts } from "../../ui/Bits";
import { Button, LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { ask } from "../../ui/Dialog";
import { Card, Loaded, PageHeader } from "../../ui/Page";
import { Progress } from "../../ui/Progress";
import { type Column, Table } from "../../ui/Table";
import { CatalogGate } from "../catalog/Catalog";
import { meaningOf } from "./columns";
import { ImportState } from "./ImportPage";
import { Mistakes } from "./Mistakes";

/** One file: what is going to happen, then how it goes, then what has come out of it. */
export default function ImportRun({ params }: PageProps) {
  const { t } = useI18n();
  const run = useQuery(importQuery(params.id ?? ""));
  return (
    <CatalogGate title={t.imports.title}>
      <Loaded query={run}>
        {(r) => (
          <>
            <PageHeader title={r.file_name} back={{ to: "/products/import", label: t.imports.back }}>
              <ImportState state={r.state} />
            </PageHeader>
            <div className="stack">
              <State run={r} />
              {r.failed > 0 && <Mistakes run={r} />}
              {r.state === "ready" && <Columns run={r} />}
            </div>
          </>
        )}
      </Loaded>
    </CatalogGate>
  );
}

/** A state that this page does not know is shown as work in progress: then nobody takes it for the end. */
function State({ run }: { run: api.ImportView }) {
  if (run.state === "ready") return <Ready run={run} />;
  if (run.state === "done" || run.state === "cancelled") return <Finished run={run} />;
  return run.state === "stuck" ? <Stuck run={run} /> : <Running run={run} />;
}

/** What the file changes, and the person may not. */
function useForbidden(r: api.ImportView) {
  const can = useCan();
  const { t } = useI18n();
  const has = (column: RegExp) => r.columns.some((c) => column.test(c.column ?? ""));
  if (has(/^(old_)?price:/) && !can("price.write")) return t.imports.noPriceRight;
  return has(/^stock$/) && !can("stock.write") ? t.imports.noStockRight : undefined;
}

function Ready({ run: r }: { run: api.ImportView }) {
  const { t, f } = useI18n();
  const i = t.imports;
  const can = useCan();
  const start = useAction(() => api.startImport({ id: r.id }));
  const discard = useAction(async () => {
    await api.cancelImport({ id: r.id });
    await navigate("/products/import");
  });
  const good = r.total - r.failed;
  const forbidden = useForbidden(r);
  return (
    <Card title={i.summary}>
      <div className="stack">
        <Facts
          rows={[
            [i.total, f.number(r.total)],
            [i.existing, f.number(r.existing)],
            // Some of the lines with mistakes point to existing variants too, so the difference may go below zero.
            [i.fresh, f.number(Math.max(0, good - r.existing))],
            [i.broken, r.failed > 0 ? <strong key="failed">{f.number(r.failed)}</strong> : i.nothingBroken],
          ]}
        />
        {good > r.existing && <p className="small soft">{i.freshHint}</p>}
        {forbidden && <Callout tone="warn">{forbidden}</Callout>}
        {good <= 0 && <Callout tone="warn">{i.allBroken}</Callout>}
        {can("catalog.write") && (
          <div className="row">
            <Button look="main" busy={start.busy} idle={!!forbidden || good <= 0} onClick={() => start.start()}>
              {i.start}
            </Button>
            <Button busy={discard.busy} onClick={() => discard.start()}>
              {i.discard}
            </Button>
          </div>
        )}
      </div>
    </Card>
  );
}

function Columns({ run: r }: { run: api.ImportView }) {
  const { t, f } = useI18n();
  const i = t.imports;
  const columns: Column<api.HeaderCell>[] = [
    { head: i.column, cell: (c) => <span className="strong">{c.title || "—"}</span> },
    { head: i.meaning, cell: (c) => (c.column ? meaningOf(c.column, t, f) : <span className="soft">{i.skipped}</span>) },
  ];
  // Two unknown columns may have the same title, so the place is a part of the key.
  const rows = r.columns.map((c, n) => ({ ...c, n }));
  return (
    <Card bare title={i.columns} about={i.columnsAbout}>
      <Table label={i.columns} rows={rows} rowKey={(c) => String((c as { n?: number }).n)} columns={columns} />
    </Card>
  );
}

function Counters({ run: r }: { run: api.ImportView }) {
  const { t, f } = useI18n();
  const i = t.imports;
  return (
    <Facts
      rows={[
        [i.created, f.number(r.created)],
        [i.updated, f.number(r.updated)],
        [i.unchanged, f.number(r.unchanged)],
        [i.failed, f.number(r.failed)],
      ]}
    />
  );
}

function Running({ run: r }: { run: api.ImportView }) {
  const { t } = useI18n();
  return (
    <Card title={t.imports.running}>
      <div className="stack">
        <Done run={r} />
        <p className="small soft">{t.imports.leave}</p>
        <div>
          <Stop run={r} />
        </div>
      </div>
    </Card>
  );
}

/** An error of the shop has stopped the work. It is not the end: it can go on from the same place. */
function Stuck({ run: r }: { run: api.ImportView }) {
  const { t } = useI18n();
  const i = t.imports;
  const can = useCan();
  const resume = useAction(() => api.startImport({ id: r.id }), i.resumed);
  const forbidden = useForbidden(r);
  return (
    <Card>
      <div className="stack">
        <div role="alert">
          <Callout tone="bad" title={i.stuckTitle}>
            {i.stuckText}
          </Callout>
        </div>
        <Done run={r} />
        {forbidden && <Callout tone="warn">{forbidden}</Callout>}
        {can("catalog.write") && (
          <div className="row">
            <Button look="main" busy={resume.busy} idle={!!forbidden} onClick={() => resume.start()}>
              {i.resume}
            </Button>
            <Stop run={r} />
            {can("system.read") && (
              <LinkButton look="quiet" to="/health">
                {i.toHealth}
              </LinkButton>
            )}
          </div>
        )}
      </div>
    </Card>
  );
}

/** How far it has gone and what has come out of it so far. */
function Done({ run: r }: { run: api.ImportView }) {
  const { t, f } = useI18n();
  return (
    <>
      <Progress label={t.imports.running} done={r.processed} all={r.total} />
      <p className="nums">{t.imports.progress(f.number(r.processed), f.number(r.total))}</p>
      <Counters run={r} />
    </>
  );
}

function Stop({ run: r }: { run: api.ImportView }) {
  const { t } = useI18n();
  const i = t.imports;
  const allowed = useCan()("catalog.write");
  const stop = useAction(async () => {
    if (!(await ask({ title: i.stopTitle, text: i.stopText, action: i.stop, danger: true }))) return;
    await api.cancelImport({ id: r.id });
  });
  if (!allowed) return null;
  return (
    <Button busy={stop.busy} onClick={() => stop.start()}>
      {i.stop}
    </Button>
  );
}

function Finished({ run: r }: { run: api.ImportView }) {
  const { t } = useI18n();
  const i = t.imports;
  const done = r.state === "done";
  return (
    <Card>
      <div className="stack">
        <div role="status">
          <Callout tone={done ? "good" : "warn"} title={done ? i.finished : i.stopped} />
        </div>
        <Counters run={r} />
        <div className="row">
          <LinkButton look="main" to="/products">
            {i.toProducts}
          </LinkButton>
          <LinkButton to="/products/import">{i.another}</LinkButton>
        </div>
      </div>
    </Card>
  );
}
