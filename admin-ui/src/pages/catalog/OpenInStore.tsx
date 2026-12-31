import { ExternalLink } from "lucide-react";
import { useI18n } from "../../i18n";
import { OutButton } from "../../ui/Button";
import { useStores } from "./StoresField";
import { pageLink } from "./storeLink";

interface Props {
  /** The stores where customers can see it. */
  stores: string[];
  addresses: Record<string, string>;
  /** The language that the form shows now. */
  language: string;
}

/** To the page of a product or a category in the storefront. Nothing if there is no such page to open. */
export function OpenInStore({ stores, addresses, language }: Props) {
  const known = useStores();
  const href = known && pageLink({ stores, addresses }, known, language, location);
  return href ? <StoreAnchor href={href} /> : null;
}

export function StoreAnchor({ href }: { href: string }) {
  const { t } = useI18n();
  return (
    <OutButton look="quiet" icon={ExternalLink} href={href}>
      {t.common.openInStore}
    </OutButton>
  );
}
