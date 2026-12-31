import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import type { CategoryNode } from "../../api/client.gen";
import { categoriesQuery } from "../../api/queries";
import { pathOf, type Tree, treeOf, withParents } from "../../lib/tree";
import type { Choice } from "../../ui/Combo";
import { useCatalog } from "./Catalog";

export interface Categories {
  tree: Tree<CategoryNode>;
  nameOf: (id: string) => string;
  /** With everything above it: «Напої › Чай». */
  pathOf: (id: string) => string;
  /** For lists of what has been chosen. Those that have just been deleted are left out. */
  choice: (id: string) => Choice[];
  /** Lines to show for a search: those whose name has all the words, and the way to them. */
  find: (text: string) => Set<string>;
}

export function useCategories() {
  const { nameOf } = useCatalog();
  const query = useQuery(categoriesQuery);
  const { data } = query;
  const categories = useMemo(() => data && categoriesOf(data, nameOf), [data, nameOf]);
  return { query, categories };
}

function categoriesOf(list: CategoryNode[], pick: (names: Record<string, string>) => string): Categories {
  const tree = treeOf(list);
  const nameOf = (id: string) => pick(tree.items.get(id)?.names ?? {});
  const path = (id: string) =>
    pathOf(tree, id)
      .map((c) => pick(c.names))
      .join(" › ");
  return {
    tree,
    nameOf,
    pathOf: path,
    choice: (id) => (tree.items.has(id) ? [{ id, name: nameOf(id), hint: path(id) }] : []),
    find(text) {
      const words = text.toLocaleLowerCase().split(/\s+/).filter(Boolean);
      const matches = list.filter((c) => {
        // In any language: the person may remember another one.
        const all = Object.values(c.names).join(" ").toLocaleLowerCase();
        return words.every((w) => all.includes(w));
      });
      return withParents(
        tree,
        matches.map((c) => c.id),
      );
    },
  };
}
