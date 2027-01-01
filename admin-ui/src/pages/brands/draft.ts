import type { Brand, BrandChanges, BrandText } from "../../api/client.gen";
import { readTexts, type Texts, textChanges } from "../catalog/texts";

const NO_TEXT: Required<BrandText> = { description_html: "", meta_title: "", meta_description: "" };

export interface BrandDraft {
  name: string;
  media_id: string | null;
  address: string;
  translations: Texts<Required<BrandText>>;
}
export function readBrand(b: Brand, languages: string[]): BrandDraft {
  const { name, media_id = null, address, translations } = b;
  return { name, media_id, address, translations: readTexts(languages, translations, NO_TEXT) };
}
/** Only what has been touched. An empty address asks for a new one out of the name. */
export function changesOf(edits: Partial<BrandDraft>, base: BrandDraft): BrandChanges {
  const { translations, address, ...rest } = edits;
  const out: BrandChanges = rest;
  if (translations) out.translations = textChanges(translations, base.translations);
  if (address !== undefined) out.address = address.trim() || null;
  return out;
}
