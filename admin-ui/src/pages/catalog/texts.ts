import type { FieldErrors } from "../../lib/form";
import { same } from "../../lib/same";

// Texts of a product or a category in several languages. In a form every language of the shop has a set of fields,
// for the server only those that say something.

export type Texts<T> = Record<string, T>;

export function readTexts<T extends object>(languages: string[], given: Record<string, Partial<T>>, empty: T): Texts<T> {
  return Object.fromEntries(languages.map((l) => [l, { ...empty, ...given[l] }]));
}
/** Only the names, for choosing the one to show. */
export const namesIn = (texts: Record<string, { name?: string }>): Record<string, string> =>
  Object.fromEntries(Object.entries(texts).map(([l, x]) => [l, x.name ?? ""]));
export const isEmpty = (texts: object | undefined) => Object.values(texts ?? {}).every((v) => !String(v).trim());

/** Only the languages that have been touched; `null` removes one that has been emptied. */
export function textChanges<T extends object>(now: Texts<T>, base: Texts<T>): Record<string, T | null> {
  const touched = Object.entries(now).filter(([l, texts]) => !same(texts, base[l]));
  return Object.fromEntries(touched.map(([l, texts]) => [l, isEmpty(texts) ? null : texts]));
}

/** One name at least, and a name wherever there is any other text. */
export const checkNames = (texts: Texts<{ name: string }>, main: string, required: string) =>
  checkTexts(texts, "name", main, required);
/** The same if the name is called differently. */
export function checkTexts<F extends string>(
  texts: Texts<Record<F, string>>,
  field: F,
  main: string,
  required: string,
): FieldErrors {
  const all = Object.keys(texts);
  const bad = all.every((l) => isEmpty(texts[l])) ? [main] : all.filter((l) => !isEmpty(texts[l]) && !texts[l]?.[field].trim());
  return Object.fromEntries(bad.map((l) => [`translations.${l}.${field}`, required]));
}

/** The language of the field that a mistake is in, if it is one that depends on the language. */
const languageOf = (field: string) => /^(?:translations|addresses)\.([^.]+)/.exec(field)?.[1];
export const isWrong = (errors: FieldErrors, language: string) => Object.keys(errors).some((k) => languageOf(k) === language);

/** The language to open so that a mistake can be seen: the present one if it has any. */
export function wrongLanguage(fields: FieldErrors, now: string): string {
  const wrong = Object.keys(fields).flatMap((k) => languageOf(k) ?? []);
  return wrong.includes(now) ? now : (wrong[0] ?? now);
}
