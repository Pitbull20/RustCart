import type { Category, CategoryChanges, CategoryText } from "../../api/client.gen";
import { readTexts, type Texts, textChanges } from "../catalog/texts";

const NO_TEXT: Required<CategoryText> = { name: "", description_html: "", meta_title: "", meta_description: "" };

export interface CategoryDraft {
  translations: Texts<Required<CategoryText>>;
  status: string;
  media_id: string | null;
  stores: string[];
}
export function readCategory(
  c: Pick<Category, "translations" | "status" | "media_id" | "stores">,
  languages: string[],
): CategoryDraft {
  const { translations, status, media_id = null, stores } = c;
  return { translations: readTexts(languages, translations, NO_TEXT), status, media_id, stores };
}
export function changesOf(edits: Partial<CategoryDraft>, base: CategoryDraft): CategoryChanges {
  const { translations, ...rest } = edits;
  return translations ? { ...rest, translations: textChanges(translations, base.translations) } : rest;
}
