import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { StoreView } from "../../api/client.gen";
import { storesQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { navigate, useLocation } from "../../lib/router";
import { SelectField } from "../../ui/Field";
import { Loaded, PageHeader } from "../../ui/Page";
import { CatalogGate } from "../catalog/Catalog";

/** The last one chosen, for all sections about the look: the menu on the left leads to them without a store. */
let last: string | null = null;
export const lastStore = () => last;

interface Props {
  title: string;
  intro?: string;
  back?: { to: string; label: string };
  children: (store: StoreView) => ReactNode;
}
/** Every store has its own look. Which one is being changed is a part of the address, so a link leads to the same one. */
export function OfStore({ title, intro, back, children }: Props) {
  const { t } = useI18n();
  const { path, query } = useLocation();
  const stores = useQuery(storesQuery);
  return (
    <CatalogGate title={title}>
      <Loaded query={stores}>
        {(all) => {
          const named = (id: string | null) => all.find((s) => s.id === id);
          // Ids grow with time, so the last choice is the oldest store: the one that the shop has begun with.
          const store =
            named(query.get("store")) ??
            named(last) ??
            all.reduce<StoreView | undefined>((a, b) => (a && a.id < b.id ? a : b), undefined);
          if (!store) return null;
          last = store.id;
          const choose = (id: string) => {
            const next = new URLSearchParams(query);
            next.set("store", id);
            void navigate(`${path}?${next}`, { replace: true });
          };
          return (
            <>
              <PageHeader title={title} intro={intro} back={back}>
                {all.length > 1 && (
                  <SelectField label={t.content.store} hideLabel value={store.id} onChange={choose}>
                    {all.map((s) => (
                      <option key={s.id} value={s.id}>
                        {s.name}
                      </option>
                    ))}
                  </SelectField>
                )}
              </PageHeader>
              <div key={store.id}>{children(store)}</div>
            </>
          );
        }}
      </Loaded>
    </CatalogGate>
  );
}
