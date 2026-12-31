import { useQuery } from "@tanstack/react-query";
import type { AutoTarget, LinkTarget } from "../../api/client.gen";
import { pagesQuery, productQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { useCatalog } from "../catalog/Catalog";
import { useCategories } from "../catalog/categories";
import { namesIn } from "../catalog/texts";

export type Target = LinkTarget | AutoTarget;
export type TargetKind = Target["kind"];

/** How the thing is called now, or `null` if it is not there any more. `undefined` while it is being read. */
export function useTargetName(target: Target): string | null | undefined {
  const { t } = useI18n();
  const { nameOf } = useCatalog();
  const { categories } = useCategories();
  const pages = useQuery({ ...pagesQuery, enabled: target.kind === "page" });
  const id = "id" in target ? target.id : "";
  const product = useQuery({ ...productQuery(id), enabled: target.kind === "product" && !!id });
  switch (target.kind) {
    case "home":
    case "categories":
    case "heading":
      return t.content.targets[target.kind];
    case "url":
      return target.url;
    case "category":
      return categories && (categories.tree.items.has(id) ? categories.pathOf(id) : null);
    case "page": {
      const page = pages.data?.find((p) => p.id === id);
      return pages.data && (page ? nameOf(page.titles) : null);
    }
    case "product":
      return product.isError ? null : product.data && nameOf(namesIn(product.data.translations));
  }
}
