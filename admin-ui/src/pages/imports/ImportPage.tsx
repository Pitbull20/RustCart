import { useQuery } from "@tanstack/react-query";
import * as api from "../../api/client.gen";
import { ApiError } from "../../api/http";
import { importsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { Link, navigate } from "../../lib/router";
import { Ago, Badge, type Tone } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { DropZone } from "../../ui/DropZone";
import { Card, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { CatalogGate } from "../catalog/Catalog";
import { Help } from "./Help";

const MAX_BYTES = 64 << 20;
const tones: Record<string, Tone> = { ready: "neutral", running: "info", stuck: "bad", done: "good", cancelled: "warn" };
export function ImportState({ state }: { state: string }) {
  const { t } = useI18n();
  return <Badge tone={tones[state] ?? "neutral"}>{named(t.imports.states, state)}</Badge>;
}

export default function ImportPage() {
  const { t } = useI18n();
  const i = t.imports;
  const editable = useCan()("catalog.write");
  return (
    <CatalogGate title={i.title}>
      <PageHeader title={i.title} intro={i.intro} back={{ to: "/products", label: t.products.title }} />
      <div className="stack">
        {editable && <Choose />}
        <Previous />
        <Help />
      </div>
    </CatalogGate>
  );
}

function Choose() {
  const { t } = useI18n();
  const i = t.imports;
  const upload = useAction(
    async (file: File) => {
      // Found out here, not after sending all of it.
      if (file.size > MAX_BYTES) throw new ApiError(0, "too_large", "");
      return (await api.uploadImport({ body: { file } })).id;
    },
    (id) => void navigate(`/products/import/${id}`),
    { inline: true },
  );
  return (
    <>
      <DropZone label={i.file} accept=".csv,.txt,text/csv" onFiles={([file]) => file && upload.start(file)}>
        {(pick) => (
          <div className="row">
            <span role="status">{upload.busy ? i.reading : i.drop}</span>
            <Button look="main" busy={upload.busy} onClick={pick}>
              {i.pick}
            </Button>
          </div>
        )}
      </DropZone>
      <Problem error={upload.problem} />
    </>
  );
}

function Previous() {
  const { t, f } = useI18n();
  const i = t.imports;
  const imports = useQuery(importsQuery);
  if (!imports.data?.length) return null;
  const columns: Column<api.ImportView>[] = [
    {
      head: i.fileName,
      cell: (x) => (
        <Link to={`/products/import/${x.id}`} className="strong">
          {x.file_name}
        </Link>
      ),
    },
    { head: i.state, cell: (x) => <ImportState state={x.state} /> },
    { head: i.created, cell: (x) => f.number(x.created), end: true },
    { head: i.updated, cell: (x) => f.number(x.updated), end: true },
    { head: i.failed, cell: (x) => f.number(x.failed), end: true },
    { head: i.when, cell: (x) => <Ago at={x.created_at} /> },
  ];
  return (
    <Card bare title={i.previous}>
      <Table label={i.previous} rows={imports.data} rowKey={(x) => x.id} columns={columns} />
    </Card>
  );
}
