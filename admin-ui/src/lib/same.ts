/** Deep equality of plain data. */
export function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || !a || !b || Array.isArray(a) !== Array.isArray(b)) return false;
  const [x, y] = [a as Record<string, unknown>, b as Record<string, unknown>];
  const keys = Object.keys(x);
  return keys.length === Object.keys(y).length && keys.every((k) => k in y && same(x[k], y[k]));
}

/** Only the fields that differ from the base: a request must not touch what the person has not touched. */
export function changed<T extends object>(now: T, base: T): Partial<T> {
  return Object.fromEntries(Object.entries(now).filter(([k, v]) => !same(v, base[k as keyof T]))) as Partial<T>;
}

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/**
 * Two people have started from `base`. Gives what `theirs` becomes with my edits on top: where only one of us has
 * changed something, that change stays; where both have, mine. Lists are taken whole.
 */
export function merge<T>(base: T, mine: T, theirs: T): T {
  if (same(mine, base)) return theirs;
  if (same(theirs, base)) return mine;
  if (!isRecord(base) || !isRecord(mine) || !isRecord(theirs)) return mine;
  const out: Record<string, unknown> = {};
  for (const k of new Set([...Object.keys(theirs), ...Object.keys(mine)])) {
    // What one has removed and the other has not touched is gone.
    const v = merge<unknown>(base[k], mine[k], theirs[k]);
    if (v !== undefined) out[k] = v;
  }
  return out as T;
}

interface Listed {
  /** Tells items apart. For those that have not been saved yet it is made up here. */
  key: string;
  id: string | null;
}
/** The same for a list whose items can be told apart. The order is mine, and what somebody has added goes to the end. */
export function mergeLists<T extends Listed>(base: T[], mine: T[], theirs: T[]): T[] {
  const [was, own, now] = [base, mine, theirs].map((list) => new Map(list.map((x) => [x.key, x]))) as [
    Map<string, T>,
    Map<string, T>,
    Map<string, T>,
  ];
  const kept = mine.flatMap((x) => {
    const [before, after] = [was.get(x.key), now.get(x.key)];
    if (before && after) return [merge(before, x, after)];
    if (!before) return [x];
    // Deleted by the other one. If I have edited it, it is needed, so it is made anew.
    return same(before, x) ? [] : [{ ...x, id: null }];
  });
  return [...kept, ...theirs.filter((x) => !was.has(x.key) && !own.has(x.key))];
}

/**
 * What a person has typed while `sent` was on its way, on top of what has come back. Whatever was new in it has got
 * its id from the server, and that must not look like a different thing: it would be created once more.
 */
export function catchUp<T>(sent: T, now: T, saved: T, bring: (base: T, mine: T, theirs: T) => T = merge): T {
  if (same(now, sent)) return saved;
  const ids = new Map<string, Listed>();
  meet(sent, saved, ids);
  return bring(named(sent, ids), named(now, ids), saved);
}
/** The server keeps the order, so a new item is found by its place. */
function meet(sent: unknown, saved: unknown, ids: Map<string, Listed>) {
  if (Array.isArray(sent) && Array.isArray(saved)) {
    if (sent.length === saved.length) sent.forEach((x, n) => void meet(x, saved[n], ids));
  } else if (isRecord(sent) && isRecord(saved)) {
    if (isNew(sent) && typeof saved.id === "string" && typeof saved.key === "string") {
      ids.set(sent.key, { key: saved.key, id: saved.id });
    }
    for (const k of Object.keys(sent)) meet(sent[k], saved[k], ids);
  }
}
const isNew = (x: Record<string, unknown>): x is Record<string, unknown> & Listed => x.id === null && typeof x.key === "string";
function named<T>(value: T, ids: Map<string, Listed>): T {
  if (Array.isArray(value)) return value.map((x) => named(x, ids)) as T;
  if (!isRecord(value)) return value;
  const inside = Object.fromEntries(Object.entries(value).map(([k, v]) => [k, named(v, ids)]));
  return { ...inside, ...(isNew(inside) ? ids.get(inside.key) : undefined) } as T;
}
