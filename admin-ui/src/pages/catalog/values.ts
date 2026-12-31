// Values of an option and of a characteristic: the same list of names in several languages, edited in the same way.

export interface ValueDraft {
  key: string;
  id: string | null;
  label: Record<string, string>;
  swatch: string | null;
  media_id: string | null;
}
interface Saved {
  id: string;
  label: Record<string, string>;
  swatch?: string | null;
  media_id?: string | null;
}
export const readValues = (values: Saved[]): ValueDraft[] =>
  values.map(({ id, label, swatch = null, media_id = null }) => ({ key: id, id, label, swatch, media_id }));

let last = 0;
export const newKey = () => {
  last += 1;
  return `new-${last}`;
};

/** `S, M, L` typed at once is three values. */
export const splitNames = (text: string) => [...new Set(text.split(/[,;\n]/).map((s) => s.trim()))].filter(Boolean);
export const sameName = (a: string, b: string) => a.trim().toLocaleLowerCase() === b.trim().toLocaleLowerCase();
export const hasName = (label: Record<string, string>, name: string) => Object.values(label).some((l) => sameName(l, name));

export const newValue = (language: string, name: string): ValueDraft => ({
  key: newKey(),
  id: null,
  label: { [language]: name },
  swatch: null,
  media_id: null,
});

/** Names in languages of the shop. If it no longer speaks one of them, the server keeps such names by itself. */
export const spoken = (label: Record<string, string>, languages: string[]) =>
  Object.fromEntries(Object.entries(label).filter(([l, v]) => languages.includes(l) && v.trim()));
