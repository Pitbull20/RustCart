import type { ContentPage, PageChanges, PageText } from "../../api/client.gen";
import { addressChanges, readAddresses } from "../catalog/addresses";
import { readTexts, type Texts, textChanges } from "../catalog/texts";

const NO_TEXT: Required<PageText> = { title: "", body_html: "", meta_title: "", meta_description: "" };

export interface PageDraft {
  translations: Texts<Required<PageText>>;
  addresses: Record<string, string>;
  status: string;
  stores: string[];
}
export function readPage(
  { translations, addresses, status, stores }: Pick<ContentPage, "translations" | "addresses" | "status" | "stores">,
  languages: string[],
): PageDraft {
  return {
    translations: readTexts(languages, translations, NO_TEXT),
    addresses: readAddresses(addresses, languages),
    status,
    stores,
  };
}
export function changesOf(edits: Partial<PageDraft>, base: PageDraft): PageChanges {
  const { translations, addresses, ...rest } = edits;
  const out: PageChanges = rest;
  if (translations) out.translations = textChanges(translations, base.translations);
  if (addresses) out.addresses = addressChanges(addresses, base.addresses);
  return out;
}
export const titlesIn = (texts: Record<string, { title?: string }>): Record<string, string> =>
  Object.fromEntries(Object.entries(texts).map(([l, x]) => [l, x.title ?? ""]));
