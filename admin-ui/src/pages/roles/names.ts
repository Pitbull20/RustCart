import type { RoleView } from "../../api/client.gen";
import type { Messages } from "../../i18n";

export const EVERYTHING = "*";

/** The server creates the first role itself and calls it "Owner" in English. Its own name is kept if somebody has changed it. */
export function roleName(role: Pick<RoleView, "name" | "permissions"> | undefined, t: Messages): string {
  if (!role) return "—";
  return role.name === "Owner" && role.permissions.includes(EVERYTHING) ? t.team.roles.owner : role.name;
}
