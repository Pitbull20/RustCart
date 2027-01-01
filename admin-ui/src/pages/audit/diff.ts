import { same } from "../../lib/same";

/** One line of what an audit record says about the change. */
export type Line =
  | { field: string; kind: "changed"; from: unknown; to: unknown }
  | { field: string; kind: "list"; added: unknown[]; removed: unknown[] }
  | { field: string; kind: "value"; value: unknown };

export const isEmpty = (v: unknown): boolean =>
  v == null || v === "" || (typeof v === "object" && Object.values(v).every(isEmpty));

const isPair = (v: unknown): v is { from: unknown; to: unknown } =>
  typeof v === "object" && v !== null && !Array.isArray(v) && Object.keys(v).length === 2 && "from" in v && "to" in v;

function pair(field: string, from: unknown, to: unknown): Line {
  if (!Array.isArray(from) || !Array.isArray(to)) return { field, kind: "changed", from, to };
  const without = (a: unknown[], b: unknown[]) => a.filter((x) => !b.some((y) => same(x, y)));
  return { field, kind: "list", added: without(to, from), removed: without(from, to) };
}

/**
 * Commands of the server describe changes in a few ways: `{field: {from, to}}`, `{field: value}`, and for roles
 * `{from: [...], to: [...]}` about the rights themselves.
 */
export function readDiff(diff: Record<string, unknown>): Line[] {
  const { from, to, ...rest } = diff;
  // Mail has a field that is called so: the address of the sender.
  if (isPair(from) && !("to" in diff)) return readDiff({ ...rest, sender: from });
  const lines = Object.entries(rest).map(
    ([field, v]): Line => (isPair(v) ? pair(field, v.from, v.to) : { field, kind: "value", value: v }),
  );
  if ("from" in diff && "to" in diff) lines.push(pair(Array.isArray(to) ? "permissions" : "version", from, to));
  else if ("from" in diff || "to" in diff) lines.push({ field: "to" in diff ? "to" : "from", kind: "value", value: to ?? from });
  // A new product has dozens of fields that nobody has filled in.
  return lines.filter((l) => !(l.kind === "changed" && isEmpty(l.from) && isEmpty(l.to)));
}
