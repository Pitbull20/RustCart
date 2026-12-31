import type { BulkAction } from "../../../api/client.gen";
import type { Messages } from "../../../i18n";
import { compare, isZero, places, plain } from "../../../lib/decimal";
import type { FieldErrors } from "../../../lib/form";

export const KINDS = [
  "set_status",
  "change_prices",
  "add_categories",
  "remove_categories",
  "set_brand",
  "add_stores",
  "remove_stores",
] as const satisfies BulkAction["do"][];
export type Kind = (typeof KINDS)[number];

/** Everything that the dialog may ask, for all actions together: changing the mind must not lose what was chosen. */
export interface BulkDraft {
  kind: Kind;
  status: string;
  brand: string | null;
  categories: string[];
  stores: string[];
  direction: "cheaper" | "dearer";
  percent: string;
  currency: string;
  step: string;
  crossOut: boolean;
}
export const signed = (d: Pick<BulkDraft, "direction" | "percent">) => {
  const n = plain(d.percent);
  return n && (d.direction === "cheaper" ? `-${n}` : n);
};

export function checkBulk(d: BulkDraft, t: Messages): FieldErrors {
  const b = t.products.bulk;
  if (d.kind.endsWith("_categories") && !d.categories.length) return { categories: b.pickSomething };
  if (d.kind.endsWith("_stores") && !d.stores.length) return { stores: b.pickSomething };
  if (d.kind !== "change_prices") return {};
  const n = plain(d.percent);
  const limit = d.direction === "cheaper" ? "99.99" : "1000";
  return !n || isZero(n) || compare(n, limit) > 0 || places(n) > 2 ? { percent: t.products.prices.percentBad } : {};
}

export function actionOf(d: BulkDraft): BulkAction {
  switch (d.kind) {
    case "set_status":
      return { do: d.kind, status: d.status };
    case "set_brand":
      return { do: d.kind, brand_id: d.brand };
    case "add_categories":
    case "remove_categories":
      return { do: d.kind, categories: d.categories };
    case "add_stores":
    case "remove_stores":
      return { do: d.kind, stores: d.stores };
    case "change_prices": {
      const cross_out = d.direction === "cheaper" && d.crossOut;
      return { do: d.kind, currency: d.currency, percent: signed(d) ?? "0", round_to: d.step, cross_out };
    }
  }
}
