import type { AuditRecord } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { Picture } from "../../ui/Picture";
import css from "./AuditPage.module.css";
import { isEmpty, type Line, readDiff } from "./diff";
import type { NameOf } from "./names";

interface Around {
  nameOf: NameOf;
  /** What states are called for this kind of thing: an active employee and an active product are different words. */
  states: Record<string, string>;
}

export function RecordLine({ record: r, nameOf }: { record: AuditRecord; nameOf: NameOf }) {
  const { t, f } = useI18n();
  const actor =
    r.actor_name ?? (r.actor_kind === "module" && r.actor_id ? nameOf(r.actor_id) : named(t.codes.actors, r.actor_kind));
  const lines = readDiff(r.diff ?? {});
  // For one's own actions the target is the same person, and there is no need to say it twice.
  const aboutSelf = r.target_id === r.actor_id;
  const own: Record<string, Record<string, string>> = {
    product: { ...t.products.statuses, ...t.products.page.kinds, hidden: t.products.variantsCard.hidden },
    attribute: t.catalog.attributes.kinds,
    category: { active: t.catalog.categories.shown, hidden: t.catalog.hidden },
    store: t.shop.stores.statuses,
    staff: t.team.staff.statuses,
  };
  const states = own[r.target_kind ?? ""] ?? { ...t.modules.states, ...t.shop.stores.statuses, ...t.team.staff.statuses };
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
                  <Path field={l.field} nameOf={nameOf} />: <Change line={l} {...{ nameOf, states }} />
                </li>
              ))}
            </ul>
          </details>
        )}
      </div>
    </li>
  );
}
/** Parts of a path that say nothing to a person: what follows them is clear without it. */
const SILENT = ["translations", "prices"];
/** What only programs need in a long record about something new. */
const TECHNICAL = ["id", "position"];
const LANGUAGE = /^[a-z]{2}(-[A-Z][A-Za-z]+)?$/;

/** `translations.uk.name` → «українська · Назва». */
function Path({ field, nameOf }: { field: string; nameOf: NameOf }) {
  const { t, f } = useI18n();
  const parts = field.split(".");
  const known: Record<string, string> = t.codes.fields;
  return parts
    .filter((p) => parts.length === 1 || !SILENT.includes(p))
    .map((p) => known[p] ?? (LANGUAGE.test(p) ? f.language(p) : nameOf(p)))
    .join(" · ");
}

function Change({ line, ...around }: { line: Line } & Around) {
  const { t } = useI18n();
  const a = t.system.audit;
  const show = (v: unknown) => <Value value={v} field={line.field} {...around} />;
  if (line.kind === "value") return show(line.value);
  if (line.kind === "changed") {
    // Something new has replaced nothing, and what has been removed is replaced by nothing.
    if (isEmpty(line.from)) return <span className={css.to}>{show(line.to)}</span>;
    if (isEmpty(line.to)) {
      return (
        <span className={css.from}>
          {a.removed} {show(line.from)}
        </span>
      );
    }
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

function Value({ value, field, nameOf, states }: { value: unknown; field: string } & Around) {
  const { t, f } = useI18n();
  const last = field.split(".").at(-1) ?? "";
  if (isEmpty(value)) return t.system.audit.nothing;
  if (typeof value === "boolean") return value ? t.common.yes : t.common.no;
  if (typeof value === "number") return field === "bytes" ? f.bytes(value) : f.number(value);
  if (typeof value === "string") {
    if (field === "permissions") return value === "*" ? t.team.roles.everything : named(t.codes.permissions, value);
    if (last === "status" || last === "state" || last === "kind") return named(states, value);
    if (last === "media" || last === "media_id") return <Picture id={value} />;
    if (last === "country") return f.country(value);
    // The log is for finding out who has changed the text, not for reading it with its marks.
    if (last.endsWith("_html")) return value.replaceAll(/<[^>]*>?/g, " ").trim();
    return nameOf(value);
  }
  if (Array.isArray(value)) {
    return value.map((v, i) => (
      // biome-ignore lint/suspicious/noArrayIndexKey: a record never changes
      <span key={i}>
        {i > 0 && "; "}
        <Value value={v} {...{ field, nameOf, states }} />
      </span>
    ));
  }
  if (isGrant(value)) return `${nameOf(value.role_id)} (${value.store_id ? nameOf(value.store_id) : t.common.everywhere})`;
  return (
    <ul className={css.inside}>
      {Object.entries(value as object)
        .filter(([k, v]) => !isEmpty(v) && !TECHNICAL.includes(k))
        .map(([k, v]) => (
          <li key={k}>
            {/* Alone it is what something was before, and inside of something it is where a step begins. */}
            <Path field={k === "from" ? "at_least" : k} nameOf={nameOf} />: <Value value={v} field={k} {...{ nameOf, states }} />
          </li>
        ))}
    </ul>
  );
}
const isGrant = (v: unknown): v is { role_id: string; store_id?: string | null } =>
  typeof v === "object" && v !== null && "role_id" in v && typeof v.role_id === "string";
