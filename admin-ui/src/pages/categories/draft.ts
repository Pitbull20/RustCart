import type { Category, CategoryChanges, CategoryText } from "../../api/client.gen";
import { addressChanges, readAddresses } from "../catalog/addresses";
import { readTexts, type Texts, textChanges } from "../catalog/texts";

const NO_TEXT: Required<CategoryText> = { name: "", description_html: "", meta_title: "", meta_description: "" };

export interface CategoryDraft {
  translations: Texts<Required<CategoryText>>;
  addresses: Record<string, string>;
  status: string;
  media_id: string | null;
  stores: string[];
}
export function readCategory(
  c: Pick<Category, "translations" | "addresses" | "status" | "media_id" | "stores">,
  languages: string[],
): CategoryDraft {
  const { translations, addresses, status, media_id = null, stores } = c;
  return {
    translations: readTexts(languages, translations, NO_TEXT),
    addresses: readAddresses(addresses, languages),
    status,
    media_id,
    stores,
  };
}
export function changesOf(edits: Partial<CategoryDraft>, base: CategoryDraft): CategoryChanges {
  const { translations, addresses, ...rest } = edits;
  const out: CategoryChanges = rest;
  if (translations) out.translations = textChanges(translations, base.translations);
  if (addresses) out.addresses = addressChanges(addresses, base.addresses);
  return out;
}
