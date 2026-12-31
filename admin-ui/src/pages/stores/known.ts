import { useMemo } from "react";
import { useI18n } from "../../i18n";
import type { Choice } from "../../ui/Combo";

// The browser knows the names of languages but gives no list of them. These are the ones shops are most often made in.
const LANGUAGES =
  "ar az be bg bn bs ca cs da de el en es et eu fa fi fil fr ga gl he hi hr hu hy id is it ja ka kk ko lt lv mk mn ms nb nl pl pt pt-BR ro sk sl sq sr sv ta th tr uk ur uz vi zh-Hans zh-Hant".split(
    " ",
  );

/** Languages and currencies to choose from, named in the language of the admin panel. */
export function useKnown(): { languages: Choice[]; currencies: Choice[] } {
  const { f } = useI18n();
  return useMemo(
    () => ({
      languages: LANGUAGES.map((id) => ({ id, name: f.language(id) })).sort((a, b) => f.compare(a.name, b.name)),
      currencies: Intl.supportedValuesOf("currency")
        .sort(f.compare)
        .map((id) => ({ id, name: `${id} — ${f.currency(id)}` })),
    }),
    [f],
  );
}
