import type { OrdersAsked } from "../../api/queries";

// What the list shows is written in the address, as for products: one can go back to it or send it to somebody.

export const ONLY = ["all", "to_ship", "unpaid", "completed", "cancelled", "money_left"] as const;
export type Only = (typeof ONLY)[number];
export interface Filter {
  q: string;
  only: Only;
  /** Empty for all stores. */
  store: string;
  page: number;
}
export const ANY: Filter = { q: "", only: "all", store: "", page: 1 };
export const SIZE = 50;

export function readFilter(query: URLSearchParams): Filter {
  const page = Number(query.get("page"));
  return {
    q: query.get("q") ?? "",
    only: ONLY.find((o) => o === query.get("only")) ?? "all",
    store: query.get("store") ?? "",
    page: Number.isInteger(page) && page > 1 ? page : 1,
  };
}
export function addressOf(f: Filter): string {
  const all = { only: f.only === "all" ? "" : f.only, q: f.q, store: f.store, page: f.page > 1 ? String(f.page) : "" };
  const query = new URLSearchParams(Object.entries(all).filter(([, v]) => v));
  return `/orders${query.size ? `?${query}` : ""}`;
}
export const conditions = ({ q, only, store, page }: Filter): OrdersAsked => ({
  q: q.trim() || undefined,
  only,
  store: store || undefined,
  page,
  limit: SIZE,
});
