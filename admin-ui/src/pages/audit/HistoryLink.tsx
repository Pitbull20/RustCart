import { History } from "lucide-react";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { LinkButton } from "../../ui/Button";

/** To the part of the activity log that is about this very thing. */
export function HistoryLink({ kind, id }: { kind: string; id: string }) {
  const { t } = useI18n();
  if (!useCan()("audit.read")) return null;
  return (
    <LinkButton look="quiet" icon={History} to={`/audit?${new URLSearchParams({ kind, id })}`}>
      {t.common.history}
    </LinkButton>
  );
}
