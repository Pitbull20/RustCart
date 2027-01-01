import { useQuery } from "@tanstack/react-query";
import { createContext, type ReactNode, useContext, useMemo, useState } from "react";
import type { CatalogMeta } from "../../api/client.gen";
import { ApiError } from "../../api/http";
import { catalogQuery } from "../../api/queries";
import { nameIn } from "../../lib/describe";
import { Card, Loaded, PageHeader } from "../../ui/Page";
import { NoStore } from "../stores/ByStore";

export interface Catalog extends CatalogMeta {
  /**
   * What to call something that has names in several languages. In the main language of the shop, not of the admin
   * panel: this is how the server sorts and finds them.
   */
  nameOf: (names: Record<string, string>) => string;
}
const Context = createContext<Catalog | null>(null);
export function useCatalog(): Catalog {
  const c = useContext(Context);
  if (!c) throw new Error("no CatalogGate");
  return c;
}

/** The language in which texts of a form are shown now. It begins with the main one. */
export const useTextLanguage = () => useState(useCatalog().main_language);

/** Everything about products needs to know languages and currencies, and these come from stores. */
export function CatalogGate({ title, children }: { title: string; children: ReactNode }) {
  const meta = useQuery(catalogQuery);
  const value = useMemo(
    () => meta.data && { ...meta.data, nameOf: (names: Record<string, string>) => nameIn(names, meta.data.main_language) },
    [meta.data],
  );
  if (value) return <Context value={value}>{children}</Context>;
  const noStore = meta.error instanceof ApiError && meta.error.code === "no_store";
  return (
    <>
      <PageHeader title={title} />
      <Card bare>{noStore ? <NoStore /> : <Loaded query={meta}>{() => null}</Loaded>}</Card>
    </>
  );
}
