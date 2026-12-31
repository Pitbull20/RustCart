import {
  Blocks,
  Files,
  HeartPulse,
  KeyRound,
  type LucideIcon,
  ScrollText,
  Settings,
  ShieldCheck,
  Store,
  Users,
} from "lucide-react";
import { type ComponentType, lazy } from "react";
import type { Messages } from "../i18n";
import type { Params } from "../lib/router";

export type PageProps = { params: Params };
type Load = () => Promise<{ default: ComponentType<PageProps> }>;
type Shell = Messages["shell"];

interface Section {
  id: keyof Shell["sections"];
  group: keyof Shell["groups"];
  path: string;
  icon: LucideIcon;
  /** The right without which the section is not shown. */
  needs: string;
  /** Every page is a separate file, loaded when it is opened for the first time. The first match wins. */
  pages: Record<string, ComponentType<PageProps>>;
  /** Shortcuts for the search window. */
  actions?: { id: keyof Shell["do"]; to: string; needs: string }[];
}
const page = (load: Load) => lazy(load);

/** The whole map of the admin panel. A new section is one more entry here and a folder in `pages`. */
export const sections: Section[] = [
  {
    id: "stores",
    group: "shop",
    path: "/stores",
    icon: Store,
    needs: "store.read",
    pages: {
      "/stores": page(() => import("../pages/stores/StoreList")),
      "/stores/new": page(() => import("../pages/stores/NewStore")),
      "/stores/:id": page(() => import("../pages/stores/StorePage")),
    },
    actions: [{ id: "newStore", to: "/stores/new", needs: "store.write" }],
  },
  {
    id: "files",
    group: "shop",
    path: "/files",
    icon: Files,
    needs: "media.read",
    pages: { "/files": page(() => import("../pages/files/FilesPage")) },
  },
  {
    id: "staff",
    group: "team",
    path: "/staff",
    icon: Users,
    needs: "staff.read",
    pages: {
      "/staff": page(() => import("../pages/staff/StaffList")),
      "/staff/new": page(() => import("../pages/staff/InvitePage")),
      "/staff/:id": page(() => import("../pages/staff/StaffPage")),
    },
    actions: [{ id: "invite", to: "/staff/new", needs: "staff.write" }],
  },
  {
    id: "roles",
    group: "team",
    path: "/roles",
    icon: ShieldCheck,
    needs: "staff.read",
    pages: {
      "/roles": page(() => import("../pages/roles/RoleList")),
      "/roles/new": page(() => import("../pages/roles/RolePage")),
      "/roles/:id": page(() => import("../pages/roles/RolePage")),
    },
    actions: [{ id: "newRole", to: "/roles/new", needs: "staff.write" }],
  },
  {
    id: "keys",
    group: "team",
    path: "/api-keys",
    icon: KeyRound,
    needs: "staff.read",
    pages: {
      "/api-keys": page(() => import("../pages/keys/KeyList")),
      "/api-keys/new": page(() => import("../pages/keys/NewKey")),
    },
    actions: [{ id: "newKey", to: "/api-keys/new", needs: "api_client.write" }],
  },
  {
    id: "modules",
    group: "system",
    path: "/modules",
    icon: Blocks,
    needs: "module.read",
    pages: {
      "/modules": page(() => import("../pages/modules/ModuleList")),
      "/modules/install": page(() => import("../pages/modules/InstallPage")),
      "/modules/:id": page(() => import("../pages/modules/ModulePage")),
      "/modules/:id/:tab": page(() => import("../pages/modules/ModulePage")),
    },
    actions: [{ id: "install", to: "/modules/install", needs: "module.manage" }],
  },
  {
    id: "settings",
    group: "system",
    path: "/settings",
    icon: Settings,
    needs: "setting.read",
    pages: { "/settings": page(() => import("../pages/settings/SettingsPage")) },
  },
  {
    id: "health",
    group: "system",
    path: "/health",
    icon: HeartPulse,
    needs: "system.read",
    pages: { "/health": page(() => import("../pages/health/HealthPage")) },
  },
  {
    id: "audit",
    group: "system",
    path: "/audit",
    icon: ScrollText,
    needs: "audit.read",
    pages: { "/audit": page(() => import("../pages/audit/AuditPage")) },
  },
];
/** Pages that any signed-in person has. */
export const personal: Section["pages"] = {
  "/": page(() => import("../pages/home/HomePage")),
  "/profile": page(() => import("../pages/profile/ProfilePage")),
};
