// The server gives the tree of categories as a flat list: parents go before children, neighbours in their order.

export interface Item {
  id: string;
  parent_id?: string | null;
}
export interface Tree<T extends Item = Item> {
  items: Map<string, T>;
  /** Ids of children in their order; `null` is the top level. */
  children: Map<string | null, string[]>;
}
/** A line on the screen. */
export interface Row {
  id: string;
  depth: number;
  /** The place among neighbours, from 0, and how many of them there are. */
  index: number;
  count: number;
  open: boolean;
  parent: boolean;
}
/** Where a category is or is going to be. `index` does not count the category itself. */
export interface Place {
  parent: string | null;
  index: number;
}
/** The server does not allow more. */
export const MAX_DEPTH = 10;

export function treeOf<T extends Item>(list: T[]): Tree<T> {
  const children = Map.groupBy(list, (x) => x.parent_id ?? null);
  return {
    items: new Map(list.map((x) => [x.id, x])),
    children: new Map([...children].map(([parent, all]) => [parent, all.map((x) => x.id)])),
  };
}
export const childrenOf = (t: Tree, parent: string | null) => t.children.get(parent) ?? [];

/** Lines that can be seen now, from top to bottom. With `only` everything else is skipped. */
export function rowsOf(t: Tree, isOpen: (id: string) => boolean, only?: Set<string>): Row[] {
  const out: Row[] = [];
  const walk = (parent: string | null, depth: number) => {
    const ids = childrenOf(t, parent).filter((id) => !only || only.has(id));
    ids.forEach((id, index) => {
      const hasChildren = childrenOf(t, id).some((c) => !only || only.has(c));
      const open = hasChildren && isOpen(id);
      out.push({ id, depth, index, count: ids.length, open, parent: hasChildren });
      if (open) walk(id, depth + 1);
    });
  };
  walk(null, 0);
  return out;
}

/** From the root down to the category itself. */
export function pathOf<T extends Item>(t: Tree<T>, id: string): T[] {
  const path: T[] = [];
  for (let x = t.items.get(id); x; x = x.parent_id ? t.items.get(x.parent_id) : undefined) path.unshift(x);
  return path;
}
/** The category and everything inside it. */
export function branchOf(t: Tree, id: string): string[] {
  return [id, ...childrenOf(t, id).flatMap((c) => branchOf(t, c))];
}
/** How many levels the branch takes. */
const heightOf = (t: Tree, id: string): number => 1 + Math.max(0, ...childrenOf(t, id).map((c) => heightOf(t, c)));

/** Those that match, together with everything above them. */
export function withParents(t: Tree, matches: string[]): Set<string> {
  return new Set(matches.flatMap((id) => pathOf(t, id).map((x) => x.id)));
}

// ---------- Moving ----------

export function placeOf(t: Tree, id: string): Place {
  const parent = t.items.get(id)?.parent_id ?? null;
  return { parent, index: childrenOf(t, parent).indexOf(id) };
}
/** The same tree with one branch in another place. */
export function moved<T extends Item>(t: Tree<T>, id: string, to: Place): Tree<T> {
  const item = t.items.get(id);
  if (!item) return t;
  const children = new Map(t.children);
  const from = item.parent_id ?? null;
  children.set(
    from,
    childrenOf(t, from).filter((x) => x !== id),
  );
  children.set(to.parent, (children.get(to.parent) ?? []).toSpliced(to.index, 0, id));
  return { items: new Map(t.items).set(id, { ...item, parent_id: to.parent }), children };
}
/** The neighbour in front of which the category stands; `null` if it is the last one. */
export function nextTo(t: Tree, id: string): string | null {
  const { parent, index } = placeOf(t, id);
  return childrenOf(t, parent)[index + 1] ?? null;
}

export type Step = "up" | "down" | "in" | "out";
/** One press of an arrow. `null` when there is nowhere to go. */
export function stepOf(t: Tree, id: string, step: Step): Place | null {
  const { parent, index } = placeOf(t, id);
  const neighbours = childrenOf(t, parent);
  if (step === "up") return index > 0 ? { parent, index: index - 1 } : null;
  if (step === "down") return index < neighbours.length - 1 ? { parent, index: index + 1 } : null;
  if (step === "out") return parent ? { parent: placeOf(t, parent).parent, index: placeOf(t, parent).index + 1 } : null;
  const above = neighbours[index - 1];
  if (!above || pathOf(t, above).length + heightOf(t, id) > MAX_DEPTH) return null;
  return { parent: above, index: childrenOf(t, above).length };
}

/**
 * The place for a branch dropped between two lines. `rows` are the visible ones without the branch, `gap` is the number
 * of lines above, `depth` is what the pointer asks for: the same gap may belong to several levels.
 */
export function dropAt(t: Tree, id: string, rows: Row[], gap: number, depth: number): Place {
  const above = rows[gap - 1];
  if (!above) return { parent: null, index: 0 };
  const deepest = Math.min(above.depth + 1, MAX_DEPTH - heightOf(t, id));
  const level = Math.max(rows[gap]?.depth ?? 0, Math.min(depth, deepest));
  if (level > above.depth) return { parent: above.id, index: 0 };
  // The last line above on the wanted level is the neighbour to stand after.
  let n = gap - 1;
  while (n > 0 && (rows[n]?.depth ?? 0) > level) n -= 1;
  const neighbour = rows[n]?.id ?? above.id;
  const { parent } = placeOf(t, neighbour);
  const others = childrenOf(t, parent).filter((x) => x !== id);
  return { parent, index: others.indexOf(neighbour) + 1 };
}
