import type { ModuleView, Obstacle } from "../../api/client.gen";
import { type Lang, localized, type Messages } from "../../i18n";

/** `module.toml` as JSON. The API describes it only as "an object"; this is the part that we show. */
export interface Manifest {
  id: string;
  version: string;
  name: Record<string, string>;
  description?: Record<string, string>;
  provides?: Record<string, { on_error?: string | null; events?: string[] }>;
  permissions?: Record<string, unknown>;
  schedule?: { task: string; cron: string }[];
  admin?: { page?: { title: Record<string, string>; permission: string }[] };
}
export const manifestOf = (m: Pick<ModuleView, "manifest">) => m.manifest as unknown as Manifest;
export const moduleName = (m: Pick<ModuleView, "id" | "manifest">, lang: Lang) => localized(manifestOf(m).name, lang) ?? m.id;

/** The same keys as in `Inspection.asks`, for a module that is already installed. */
export function permissionsOf(m: Manifest): string[] {
  return Object.entries(m.permissions ?? {}).flatMap(([name, v]) => {
    if (name === "net" || name === "send_to") return (v as string[]).map((domain) => `${name}:${domain}`);
    if (name === "customers.pii") return v ? [name] : [];
    if (typeof v === "string") return [`${name}:${v}`];
    return v ? [name] : [];
  });
}
/** In plain words what a permission lets the module do. */
export function permissionText(key: string, t: Messages): string {
  if (key.startsWith("net:")) return t.modules.asks.net(key.slice(4));
  if (key.startsWith("send_to:")) return t.modules.asks.sendTo(key.slice(8));
  const text = (t.modules.asks as Record<string, unknown>)[key];
  return typeof text === "string" ? text : t.modules.asks.unknown(key);
}
/** Personal data together with a way out is the one combination that isolation cannot make safe: an address that somebody is
 * sent to may say a lot too. */
export const mayLeak = (keys: string[]) => keys.includes("customers.pii") && keys.some((k) => /^(net|send_to):/.test(k));

/** Why the package cannot be installed. A reason that this version does not know is shown as the server puts it. */
export function problemText(problem: Obstacle, installed: string | null | undefined, t: Messages): string {
  const known: Record<string, string> = {
    not_newer: t.modules.problems.notNewer(installed ?? ""),
    other_publisher: t.modules.problems.otherPublisher,
    db_closed: t.modules.problems.dbClosed,
  };
  return known[problem.code] ?? problem.detail;
}
