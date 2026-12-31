import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { CheckField, FieldError } from "../../ui/Field";
import { Loaded } from "../../ui/Page";

/** The stores that this person may see; `undefined` while they are being read, or if there is no right to. */
export function useStores() {
  return useQuery({ ...storesQuery, enabled: useCan()("store.read") }).data;
}

interface Props {
  value: string[];
  onChange: (stores: string[]) => void;
  error?: string;
}
/** In which stores it is. Stores that this person may not see stay as they are. */
export function StoresField({ value, onChange, error }: Props) {
  const { t } = useI18n();
  const stores = useStores() ?? [];
  const others = value.filter((id) => !stores.some((s) => s.id === id)).length;
  // With one store there is nothing to choose, unless something has been taken away from it.
  if (!stores.length || (stores.length === 1 && value.length === 1 && !others)) return null;
  return (
    <fieldset className="stack-s">
      <legend className="strong">{t.catalog.stores}</legend>
      {stores.map((s) => (
        <CheckField
          key={s.id}
          label={s.name}
          value={value.includes(s.id)}
          onChange={(on) => onChange(on ? [...value, s.id] : value.filter((id) => id !== s.id))}
        />
      ))}
      {others > 0 && <p className="small soft">{t.catalog.otherStores(others)}</p>}
      {!value.length && <p className="small soft">{t.catalog.noStores}</p>}
      <FieldError>{error}</FieldError>
    </fieldset>
  );
}

/** Something new goes to all stores, so they have to be known before the form is drawn. */
export function WithStores({ children }: { children: (stores: string[]) => ReactNode }) {
  const allowed = useCan()("store.read");
  const stores = useQuery({ ...storesQuery, enabled: allowed });
  if (!allowed) return children([]);
  return <Loaded query={stores}>{(list) => children(list.map((s) => s.id))}</Loaded>;
}
