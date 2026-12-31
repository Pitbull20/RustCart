import { useI18n } from "../../i18n";
import { TextField } from "../../ui/Field";
import { useCatalog } from "./Catalog";
import { useStores } from "./StoresField";
import { prefixIn } from "./storeLink";

interface Props {
  language: string;
  /** As it is typed and as it is saved. */
  value: string;
  saved: string;
  /** Without a name in the language there is nothing to make an address of. */
  named: boolean;
  /** Where the thing is sold or shown: the prefix of the address depends on it. */
  stores: string[];
  onChange: (value: string) => void;
  error?: string;
}

/** The address of the page in the storefront, in one language. */
export function AddressField({ language, value, saved, named, stores, onChange, error }: Props) {
  const { t } = useI18n();
  const a = t.catalog.address;
  const main = useCatalog().main_language;
  const known = useStores() ?? [];
  const hint = () => {
    if (saved) return value.trim() ? a.kept : a.renewed;
    return named || language === main ? a.auto : a.later;
  };
  return (
    <TextField
      label={a.label}
      hint={hint()}
      error={error}
      prefix={prefixIn(stores, known, language, main)}
      placeholder={a.fromName}
      value={value}
      onChange={onChange}
      autoComplete="off"
      spellCheck={false}
      wide
    />
  );
}
