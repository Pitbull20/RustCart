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
