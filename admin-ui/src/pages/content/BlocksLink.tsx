import { LayoutTemplate } from "lucide-react";
import type { PageKind } from "../../api/client.gen";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { LinkButton } from "../../ui/Button";

/** From a thing to the blocks on its own page. */
export function BlocksLink({ kind, id }: { kind: PageKind; id: string }) {
  const { t } = useI18n();
  if (!useCan()("content.read")) return null;
  return (
    <LinkButton look="quiet" icon={LayoutTemplate} to={`/blocks/${kind}?entity=${id}`}>
      {t.content.blocks.ofThis}
    </LinkButton>
  );
}
