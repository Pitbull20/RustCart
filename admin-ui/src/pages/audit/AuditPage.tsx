import { useInfiniteQuery } from "@tanstack/react-query";
import { ScrollText } from "lucide-react";
import { auditQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { useLocation } from "../../lib/router";
import { Button, LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import css from "./AuditPage.module.css";
import { useNames } from "./names";
import { RecordLine } from "./Record";

export default function AuditPage() {
  const { t, f } = useI18n();
  const { query } = useLocation();
  const [kind, id] = [query.get("kind"), query.get("id")];
  const target = kind && id ? { kind, id } : undefined;
  const records = useInfiniteQuery(auditQuery(target));
  const nameOf = useNames(records.data ?? [], target);
  return (
    <>
      <PageHeader title={t.system.audit.title} intro={t.system.audit.intro} />
      <div className="stack">
        {target && (
          <Callout tone="info">
            <div className="spread">
              <p>
                {t.system.audit.filtered}{" "}
                <strong>
                  {named(t.codes.targets, target.kind)} {nameOf(target.id)}
                </strong>
              </p>
              <LinkButton to="/audit">{t.system.audit.showAll}</LinkButton>
            </div>
          </Callout>
        )}
        <Card bare>
          <Loaded query={records}>
            {(list) => {
              if (!list.length) return <Empty icon={ScrollText} title={t.system.audit.empty} />;
              return [...Map.groupBy(list, (r) => f.date(r.at))].map(([day, same]) => (
                <section key={day}>
                  <h2 className={css.day}>{day}</h2>
                  <ul>
                    {same.map((r) => (
                      <RecordLine key={r.id} record={r} nameOf={nameOf} />
                    ))}
                  </ul>
                </section>
              ));
            }}
          </Loaded>
          {records.data && records.data.length > 0 && (
            <div className={css.more}>
              {records.hasNextPage ? (
                <Button busy={records.isFetchingNextPage} onClick={() => void records.fetchNextPage()}>
                  {t.common.loadMore}
                </Button>
              ) : (
                <p className="small soft">{t.system.audit.end}</p>
              )}
            </div>
          )}
        </Card>
      </div>
    </>
  );
}
