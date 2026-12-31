import { useI18n } from "../../i18n";
import { Combo } from "../../ui/Combo";
import { useKnown } from "./known";

interface Props {
  value: string | null;
  onChange: (country: string | null) => void;
  error?: string;
}

/** Where a store sells from: its taxes are in the prices that customers see. */
export function CountryField({ value, onChange, error }: Props) {
  const { t } = useI18n();
  return (
    <Combo
      label={t.shop.stores.country}
      hint={value ? t.shop.stores.countryHint : t.shop.stores.noCountry}
      placeholder={t.common.choose}
      optional
      choices={useKnown().countries}
      value={value}
      onChange={onChange}
      clearable
      error={error}
    />
  );
}
