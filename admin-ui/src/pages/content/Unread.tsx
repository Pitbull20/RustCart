import { useI18n } from "../../i18n";
import { Callout } from "../../ui/Callout";

/** Something here has been made by a newer version of the program, before the owner has gone back to this one. */
export function Unread({ count }: { count: number }) {
  const { t } = useI18n();
  if (!count) return null;
  return (
    <Callout tone="warn" title={t.content.unread(count)}>
      <p>{t.content.unreadText}</p>
    </Callout>
  );
}
