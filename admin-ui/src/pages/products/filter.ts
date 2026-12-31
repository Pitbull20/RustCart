import type { ProductsAsked } from "../../api/queries";

// What the list shows is written in the address: so going back leads to the same place, and it can be sent to somebody.

export const SORTS = ["newest", "updated", "name"] as const;
export type Sort = (typeof SORTS)[number];

/** Empty strings mean "any". */
export interface Filter {
  q: string;
  status: string;
  /** An identifier, or `none` for products without any category. */
  category: string;
  /** Only what lies right in the category, without subcategories. This is also what numbers in the tree count. */
  direct: boolean;
  brand: string;
  store: string;
  /** An option, one of its values, a characteristic or one of its values. */
  uses: string;
  sort: Sort;
}
export const ANY: Filter = {
  q: "",
  status: "",
  category: "",
  direct: false,
  brand: "",
  store: "",
  uses: "",
  sort: "newest",
};
export const NONE = "none";
/** Whether there is a real category: "without any" has no subcategories. */
export const isInside = ({ category }: Filter) => category !== "" && category !== NONE;

export function readFilter(query: URLSearchParams): Filter {
  const of = (name: string) => query.get(name) ?? "";
  const sort = SORTS.find((s) => s === of("sort")) ?? "newest";
  const f = { ...ANY, q: of("q"), status: of("status"), category: of("category"), brand: of("brand"), store: of("store") };
  return { ...f, uses: of("uses"), direct: isInside(f) && of("direct") === "true", sort };
}
export function addressOf(f: Filter, cursor?: string): string {
  const all = Object.entries({ ...f, sort: f.sort === "newest" ? "" : f.sort, cursor: cursor ?? "" });
  const query = new URLSearchParams(all.flatMap(([k, v]) => (v ? [[k, String(v)]] : [])));
  return `/products${query.size ? `?${query}` : ""}`;
}
/** The same for the server, without the order: this is also what is exported and selected. */
export function conditions(f: Filter): Omit<ProductsAsked, "sort" | "cursor" | "limit"> {
  const { q, status, category, direct, brand, store, uses } = f;
  const given = { q: q.trim(), status, brand, store, uses, ...(isInside(f) ? { category, direct } : {}) };
  const some = Object.fromEntries(Object.entries(given).filter(([, v]) => v));
  return category === NONE ? { ...some, uncategorized: true } : some;
}
/** How many of them are set, the search aside. */
export const countOf = ({ status, category, brand, store, uses }: Filter) =>
  [status, category, brand, store, uses].filter(Boolean).length;
