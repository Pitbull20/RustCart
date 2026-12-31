import type { MenuLine } from "../../api/client.gen";
import type { Target } from "./targets";

/** A line of a menu while it is being edited: every one can be told from the others. */
export interface LineDraft {
  key: string;
  label: Record<string, string>;
  target: Target;
  children: LineDraft[];
}
/** Saved lines are called by their places, so the same menu read twice is the same. New ones get names of their own. */
export const readLines = (lines: MenuLine[], at = "saved"): LineDraft[] =>
  lines.map(({ label = {}, target, children = [] }, n) => {
    const key = `${at}.${n}`;
    return { key, label, target, children: readLines(children, key) };
  });
export const linesOf = (drafts: LineDraft[]): MenuLine[] =>
  drafts.map(({ label, target, children }) => ({ label, target, children: linesOf(children) }));

/** Changes one line wherever it is; `null` takes it away. */
export function editLine(all: LineDraft[], key: string, change: (line: LineDraft) => LineDraft | null): LineDraft[] {
  return all.flatMap((x) => {
    if (x.key === key) return change(x) ?? [];
    const children = editLine(x.children, key, change);
    return children.length === x.children.length && children.every((c, n) => c === x.children[n]) ? [x] : [{ ...x, children }];
  });
}
/** Where the server says a mistake is: `items.2.children.0`. */
export function placeOf(all: LineDraft[], key: string, at = "items"): string | null {
  for (const [n, x] of all.entries()) {
    if (x.key === key) return `${at}.${n}`;
    const inside = placeOf(x.children, key, `${at}.${n}.children`);
    if (inside) return inside;
  }
  return null;
}
