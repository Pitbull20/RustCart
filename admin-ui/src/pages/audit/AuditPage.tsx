import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { ScrollText } from "lucide-react";
import type { AuditRecord } from "../../api/client.gen";
import { auditQuery, modulesQuery, rolesQuery, staffQuery, storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { useLocation } from "../../lib/router";
import { Tag } from "../../ui/Bits";
import { Button, LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { moduleName } from "../modules/manifest";
import { roleName } from "../roles/names";
import css from "./AuditPage.module.css";
import { type Line, readDiff } from "./diff";

export default function AuditPage() {
  const { t, f } = useI18n();
  const { query } = useLocation();
  const [kind, id] = [query.get("kind"), query.get("id")];
  const target = kind && id ? { kind, id } : undefined;
  const records = useInfiniteQuery(auditQuery(target));
  const nameOf = useNames(records.data ?? []);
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
                      <Record key={r.id} record={r} nameOf={nameOf} />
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

type NameOf = (id: string) => string;
/** The first half of an identifier that has no name: enough to tell two of them apart. */
const UUID = /^([0-9a-f]{8}-[0-9a-f]{4})-[0-9a-f-]{22}$/;

/**
 * Records keep only identifiers. Names come from the lists that this person may see anyway, and for what has been
 * deleted already — from older records, where the name is a part of the change.
 */
function useNames(records: AuditRecord[]): NameOf {
  const { t, lang } = useI18n();
  const can = useCan();
  const staff = useQuery({ ...staffQuery, enabled: can("staff.read") });
  const roles = useQuery({ ...rolesQuery, enabled: can("staff.read") });
  const stores = useQuery({ ...storesQuery, enabled: can("store.read") });
  const modules = useQuery({ ...modulesQuery, enabled: can("module.read") });
  const names = new Map<string, string>([
    ...records.flatMap((r) => (r.target_id && typeof r.diff?.name === "string" ? [[r.target_id, r.diff.name] as const] : [])),
    ...(staff.data ?? []).map((x) => [x.id, x.name] as const),
    ...(roles.data ?? []).map((x) => [x.id, roleName(x, t)] as const),
    ...(stores.data ?? []).map((x) => [x.id, x.name] as const),
    ...(modules.data ?? []).map((x) => [x.id, moduleName(x, lang)] as const),
  ]);
  const settings: Record<string, string> = {
    "core.security": t.system.settings.security,
    "core.backup": t.system.settings.backup,
    "core.audit": t.system.settings.audit,
  };
  return (id) => names.get(id) ?? settings[id] ?? names.get(id.replace(/^module\./, "")) ?? id.replace(UUID, "$1…");
}

function Record({ record: r, nameOf }: { record: AuditRecord; nameOf: NameOf }) {
  const { t, f } = useI18n();
  const actor =
    r.actor_name ?? (r.actor_kind === "module" && r.actor_id ? nameOf(r.actor_id) : named(t.codes.actors, r.actor_kind));
  const lines = readDiff(r.diff ?? {});
  // For one's own actions the target is the same person, and there is no need to say it twice.
  const aboutSelf = r.target_id === r.actor_id;
  return (
    <li className={css.record}>
      <time dateTime={r.at} title={f.dateTime(r.at)}>
        {f.time(r.at)}
      </time>
      <div>
        <p>
          <span className="strong">{named(t.codes.actions, r.action)}</span>
          {r.target_id && !aboutSelf && <> — {nameOf(r.target_id)}</>}
        </p>
        <p className="small soft">
          {actor}
          {r.ip && ` · ${r.ip}`}
        </p>
        {lines.length > 0 && (
          <details className={css.diff}>
            <summary>{t.system.audit.details}</summary>
            <ul>
              {lines.map((l) => (
                <li key={l.field}>
                  {named(t.codes.fields, l.field)}: <Change line={l} nameOf={nameOf} />
                </li>
              ))}
            </ul>
          </details>
        )}
      </div>
    </li>
  );
}

function Change({ line, nameOf }: { line: Line; nameOf: NameOf }) {
  const { t } = useI18n();
  const a = t.system.audit;
  const show = (v: unknown) => <Value value={v} field={line.field} nameOf={nameOf} />;
  if (line.kind === "value") return show(line.value);
  if (line.kind === "changed") {
    return (
      <>
        <span className={css.from}>
          {a.was} {show(line.from)}
        </span>
        {", "}
        <span className={css.to}>
          {a.became} {show(line.to)}
        </span>
      </>
    );
  }
  return (
    <>
      {line.removed.length > 0 && (
        <span className={css.from}>
          {a.removed} {show(line.removed)}
        </span>
      )}
      {line.removed.length > 0 && line.added.length > 0 && ", "}
      {line.added.length > 0 && (
        <span className={css.to}>
          {a.added} {show(line.added)}
        </span>
      )}
    </>
  );
}

function Value({ value, field, nameOf }: { value: unknown; field: string; nameOf: NameOf }) {
  const { t, f } = useI18n();
  if (value === null || value === undefined || value === "" || (Array.isArray(value) && !value.length))
    return t.system.audit.nothing;
  if (typeof value === "boolean") return value ? t.common.yes : t.common.no;
  if (typeof value === "number") return field === "bytes" ? f.bytes(value) : f.number(value);
  if (typeof value === "string") {
    if (field === "permissions") return value === "*" ? t.team.roles.everything : named(t.codes.permissions, value);
    if (field === "status" || field === "state") {
      return named({ ...t.modules.states, ...t.shop.stores.statuses, ...t.team.staff.statuses }, value);
    }
    return nameOf(value);
  }
  if (Array.isArray(value)) {
    return value.map((v, i) => (
      // biome-ignore lint/suspicious/noArrayIndexKey: a record never changes
      <span key={i}>
        {i > 0 && "; "}
        <Value value={v} field={field} nameOf={nameOf} />
      </span>
    ));
  }
  if (isGrant(value)) return `${nameOf(value.role_id)} (${value.store_id ? nameOf(value.store_id) : t.common.everywhere})`;
  return <Tag>{JSON.stringify(value)}</Tag>;
}
const isGrant = (v: object): v is { role_id: string; store_id?: string | null } =>
  "role_id" in v && typeof v.role_id === "string";
