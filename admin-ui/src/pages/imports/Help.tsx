import { FileDown } from "lucide-react";
import { useI18n } from "../../i18n";
import { Tag } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Card } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { sampleOf, saveFile } from "./columns";
import css from "./Imports.module.css";

const COLUMNS = [
  ["product", "product", "1"],
  ["sku", "sku", "MUG-1"],
  ["name", "name", ""],
  ["price", "price", "249,90"],
  ["old_price", "old_price", "299,90"],
  ["status", "status", ""],
  ["brand", "brand", ""],
  ["categories", "categories", ""],
  ["option", "option:size", "XL"],
  ["attribute", "attribute:material", ""],
  ["code", "code:ean", "4820000000017"],
  ["weight_g", "weight_g", "350"],
  ["summary", "summary", ""],
  ["description", "description", ""],
  ["address", "address", "black-mug"],
] as const;

/** What the file should look like. */
export function Help() {
  const { t } = useI18n();
  const { help: h, meanings, sample } = t.imports;
  const { active, draft, archived } = t.products.statuses;
  const examples: Record<string, string> = {
    name: sample.rows.mug,
    brand: sample.rows.brand,
    categories: sample.rows.teapots,
    status: [active, draft, archived].join(", "),
  };
  const columns: Column<(typeof COLUMNS)[number]>[] = [
    { head: h.table, cell: ([, name]) => <Tag>{name}</Tag> },
    { head: t.imports.meaning, cell: ([kind]) => meanings[kind] },
    { head: h.example, cell: ([kind, , example]) => example || examples[kind] || <span className="soft">—</span> },
  ];
  return (
    <Card title={h.title}>
      <div className="stack">
        <div className="stack-s">
          <div>
            <Button icon={FileDown} onClick={() => saveFile(sample.file, sampleOf(t.imports))}>
              {h.sample}
            </Button>
          </div>
          <p className="small soft">
            {h.sampleHint} {h.exported}
          </p>
        </div>
        <ul className={css.rules}>
          {h.rules.map((r) => (
            <li key={r}>{r}</li>
          ))}
        </ul>
        <details>
          <summary>{h.table}</summary>
          <Table label={h.table} rows={[...COLUMNS]} rowKey={([kind]) => kind} columns={columns} />
          <p className="small soft">{h.also}</p>
        </details>
      </div>
    </Card>
  );
}
