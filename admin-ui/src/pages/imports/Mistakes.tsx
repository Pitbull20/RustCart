import { useInfiniteQuery } from "@tanstack/react-query";
import { FileDown } from "lucide-react";
import * as api from "../../api/client.gen";
import { importMistakesQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { Button } from "../../ui/Button";
import { Card, Loaded } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { cellOf, csvOf, meaningOf, saveFile } from "./columns";
import css from "./Imports.module.css";

/** Lines that cannot be read. They can be saved as a file, corrected and imported alone. */
export function Mistakes({ run }: { run: api.ImportView }) {
  const { t, f } = useI18n();
  const i = t.imports;
  // While the work goes on, the list grows together with the counter.
  const mistakes = useInfiniteQuery(importMistakesQuery(run.id, run.failed));
  const save = useAction(async () => {
    const known = run.columns.flatMap((c) => c.column ?? []);
    const lines = [[...known, i.mistake]];
    for (let after = 0; ; ) {
      const page = await api.importRows({ id: run.id, errors: true, after });
      lines.push(...page.map((r) => [...known.map((c) => cellOf(c, r.data[c])), textOf(r)]));
      if (page.length < 100) break;
      after = page.at(-1)?.line ?? after;
    }
    saveFile(`${run.file_name.replace(/\.\w+$/, "")}-errors.csv`, csvOf(lines));
  });
  const textOf = (r: api.ImportRowView) => {
    const { code, column } = r.error ?? { code: "", column: "" };
    return `${column ? `${meaningOf(column, t, f)}: ` : ""}${named(t.codes.errors, code)}`;
  };
  const what = (r: api.ImportRowView) => {
    const name = Object.entries(r.data).find(([k]) => k.startsWith("name:"))?.[1];
    return [r.data.sku, name].filter(Boolean).join(" · ") || "—";
  };
  const columns: Column<api.ImportRowView>[] = [
    { head: i.line, cell: (r) => <span className="nums">{r.line}</span> },
    { head: i.product, cell: what },
    { head: i.mistake, cell: textOf },
  ];
  return (
    <Card
      bare
      title={i.mistakes}
      about={i.mistakesAbout(run.failed)}
      actions={
        run.state !== "running" && (
          <Button icon={FileDown} busy={save.busy} title={i.saveHint} onClick={() => save.start()}>
            {i.save}
          </Button>
        )
      }
    >
      <Loaded query={mistakes}>
        {(rows) => <Table label={i.mistakes} rows={rows} rowKey={(r) => String(r.line)} columns={columns} />}
      </Loaded>
      {mistakes.hasNextPage && (
        <div className={css.more}>
          <Button busy={mistakes.isFetchingNextPage} onClick={() => void mistakes.fetchNextPage()}>
            {t.common.loadMore}
          </Button>
        </div>
      )}
    </Card>
  );
}
