import type { ComponentProps } from "react";
import { CatalogGate } from "../catalog/Catalog";
import { ByStore } from "../stores/ByStore";

/** Every store has its own look, and texts of it are in the languages of the catalogue. */
export function OfStore(props: ComponentProps<typeof ByStore>) {
  return (
    <CatalogGate title={props.title}>
      <ByStore {...props} />
    </CatalogGate>
  );
}
