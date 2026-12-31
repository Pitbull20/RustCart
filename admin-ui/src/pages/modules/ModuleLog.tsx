import { useInfiniteQuery } from "@tanstack/react-query";
import { RefreshCw, ScrollText } from "lucide-react";
import type { LogView } from "../../api/client.gen";
import { moduleLogQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Badge, type Tone } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Card, Empty, Loaded } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import css from "./ModulePage.module.css";

const tones: Record<string, Tone> = { debug: "neutral", info: "info", warn: "warn", error: "bad" };

export function ModuleLog({ id }: { id: string }) {
  const { t, f } = useI18n();
  const log = useInfiniteQuery(moduleLogQuery(id));
  const columns: Column<LogView>[] = [
    { head: t.modules.time, cell: (r) => <time dateTime={r.at}>{f.dateTime(r.at)}</time> },
    {
      head: t.modules.level,
      cell: (r) => <Badge tone={tones[r.level] ?? "neutral"}>{t.modules.levels[r.level] ?? r.level}</Badge>,
    },
    {
      head: t.modules.message,
      cell: (r) => (
        <>
          <p className={css.message}>{r.message}</p>
          {Object.entries(r.fields).map(([k, v]) => (
            <p key={k} className={css.fields}>
              {k} = {typeof v === "string" ? v : JSON.stringify(v)}
            </p>
          ))}
        </>
      ),
    },
  ];
  return (
    <Card
      title={t.modules.tabs.log}
      actions={
        <Button icon={RefreshCw} busy={log.isFetching && !log.isFetchingNextPage} onClick={() => void log.refetch()}>
          {t.common.refresh}
        </Button>
      }
      bare
    >
      <Loaded query={log}>
        {(list) =>
          list.length ? (
            <Table label={t.modules.tabs.log} rows={list} rowKey={(r) => r.id} columns={columns} />
          ) : (
            <Empty icon={ScrollText} title={t.modules.logEmpty}>
              {t.modules.logEmptyText}
            </Empty>
          )
        }
      </Loaded>
      {log.hasNextPage && (
        <div className={css.more}>
          <Button busy={log.isFetchingNextPage} onClick={() => void log.fetchNextPage()}>
            {t.common.loadMore}
          </Button>
        </div>
      )}
    </Card>
  );
}
