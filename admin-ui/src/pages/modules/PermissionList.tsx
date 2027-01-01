import {
  Bell,
  Boxes,
  Database,
  ExternalLink,
  Globe,
  type LucideIcon,
  Package,
  ShoppingCart,
  StickyNote,
  UserRound,
} from "lucide-react";
import type { Asked } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { Badge } from "../../ui/Bits";
import { Callout } from "../../ui/Callout";
import { mayLeak, permissionText } from "./manifest";
import css from "./PermissionList.module.css";

const icons: Record<string, LucideIcon> = {
  net: Globe,
  send_to: ExternalLink,
  kv: StickyNote,
  db: Database,
  events: Bell,
  catalog: Boxes,
  orders: ShoppingCart,
  shipments: Package,
  customers: UserRound,
};

/** What a module may do, in plain words. While updating, what the installed version did not ask for stands out. */
export function PermissionList({ asks, updating }: { asks: Asked[]; updating?: boolean }) {
  const { t } = useI18n();
  const c = t.modules.consent;
  if (!asks.length) return <p>{c.asksNothing}</p>;
  return (
    <div className="stack">
      <ul className={css.list}>
        {asks.map((a) => {
          const Icon = icons[a.key.split(/[:.]/)[0] ?? ""] ?? Globe;
          const fresh = updating && !a.granted;
          return (
            <li key={a.key} className={fresh ? css.fresh : undefined}>
              <Icon size={18} aria-hidden="true" />
              <div>
                <span className="row">
                  {permissionText(a.key, t)}
                  {fresh && <Badge tone="warn">{c.fresh}</Badge>}
                </span>
                {a.reason && <p className="small soft">{c.why(a.reason)}</p>}
              </div>
            </li>
          );
        })}
      </ul>
      {mayLeak(asks.map((a) => a.key)) && <Callout tone="warn">{c.leak}</Callout>}
    </div>
  );
}
