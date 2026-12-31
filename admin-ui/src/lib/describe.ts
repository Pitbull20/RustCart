import { ApiError } from "../api/http";
import type { Messages } from "../i18n";

/** What to tell a person about an error. */
export function describe(e: unknown, t: Messages): string {
  if (!(e instanceof ApiError)) return t.codes.errors.unexpected;
  const known: Record<string, string | undefined> = t.codes.errors;
  return known[e.code] ?? t.codes.errors.unexpected;
}
/** A text by a code from the server. A newer server may know codes that we do not; then the code itself is better than nothing. */
export function named(texts: Record<string, string>, code: string): string {
  return texts[code] ?? code;
}
/** One of the names by language: in the wanted language or in any other. */
export function nameIn(names: Record<string, string>, language: string): string {
  return names[language] || Object.values(names).find(Boolean) || "";
}
