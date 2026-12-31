import { useMemo } from "react";
import { useI18n } from "../../i18n";
import type { Choice } from "../../ui/Combo";

// The browser knows the names of languages but gives no list of them. These are the ones shops are most often made in.
const LANGUAGES =
  "ar az be bg bn bs ca cs da de el en es et eu fa fi fil fr ga gl he hi hr hu hy id is it ja ka kk ko lt lv mk mn ms nb nl pl pt pt-BR ro sk sl sq sr sv ta th tr uk ur uz vi zh-Hans zh-Hant".split(
    " ",
  );

// Neither does it list countries. These are the ones that the server knows, ISO 3166-1.
const COUNTRIES =
  "AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF WS YE YT ZA ZM ZW".split(
    " ",
  );

/** Languages, currencies and countries to choose from, named in the language of the admin panel. */
export function useKnown(): { languages: Choice[]; currencies: Choice[]; countries: Choice[] } {
  const { f } = useI18n();
  return useMemo(() => {
    const byName = (all: Choice[]) => all.sort((a, b) => f.compare(a.name, b.name));
    return {
      languages: byName(LANGUAGES.map((id) => ({ id, name: f.language(id) }))),
      currencies: Intl.supportedValuesOf("currency")
        .sort(f.compare)
        .map((id) => ({ id, name: `${id} — ${f.currency(id)}` })),
      // The code is found too: some people know it better than the name.
      countries: byName(COUNTRIES.map((id) => ({ id, name: f.country(id), hint: id }))),
    };
  }, [f]);
}
