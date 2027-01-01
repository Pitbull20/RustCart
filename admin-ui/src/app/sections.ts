import {
  Award,
  BadgePercent,
  Blocks,
  Files,
  FileText,
  FolderTree,
  HeartPulse,
  KeyRound,
  Languages,
  LayoutTemplate,
  ListChecks,
  ListTree,
  type LucideIcon,
  Mail,
  Package,
  Palette,
  Percent,
  Ruler,
  ScrollText,
  Settings,
  ShieldCheck,
  ShoppingBag,
  Store,
  Truck,
  Users,
  Warehouse,
} from "lucide-react";
import { type ComponentType, lazy } from "react";
import type { Messages } from "../i18n";
import type { Params } from "../lib/router";

export type PageProps = { params: Params };
type Load = () => Promise<{ default: ComponentType<PageProps> }>;
type Shell = Messages["shell"];

export interface SectionPage {
  Lazy: ComponentType<PageProps>;
  /** Is here as soon as the file has been fetched. */
  ready?: ComponentType<PageProps>;
  /** Fetches the file before the page is needed. */
  prepare: Load;
}

interface Section {
  id: keyof Shell["sections"];
  group: keyof Shell["groups"];
  path: string;
  icon: LucideIcon;
  /** The right without which the section is not shown. */
  needs: string;
  /** There is something here for those who have the right only in some stores. */
  byStore?: boolean;
  /** Every page is a separate file, loaded when it is opened for the first time. The first match wins. */
  pages: Record<string, SectionPage>;
  /** Shortcuts for the search window. */
  actions?: { id: keyof Shell["do"]; to: string; needs: string }[];
}
function page(load: Load): SectionPage {
  const made: SectionPage = {
    Lazy: lazy(() => made.prepare()),
    prepare: () =>
      load().then((m) => {
        made.ready = m.default;
        return m;
      }),
  };
  return made;
}

/** The whole map of the admin panel. A new section is one more entry here and a folder in `pages`. */
export const sections: Section[] = [
  {
    id: "products",
    group: "catalog",
    path: "/products",
    icon: Package,
    needs: "catalog.read",
    pages: {
      "/products": page(() => import("../pages/products/ProductList")),
      "/products/new": page(() => import("../pages/products/NewProduct")),
      "/products/import": page(() => import("../pages/imports/ImportPage")),
      "/products/import/:id": page(() => import("../pages/imports/ImportRun")),
      "/products/:id": page(() => import("../pages/products/ProductPage")),
    },
    actions: [
      { id: "newProduct", to: "/products/new", needs: "catalog.write" },
      { id: "importProducts", to: "/products/import", needs: "catalog.write" },
    ],
  },
  {
    id: "categories",
    group: "catalog",
    path: "/categories",
    icon: FolderTree,
    needs: "catalog.read",
    pages: {
      "/categories": page(() => import("../pages/categories/CategoryList")),
      "/categories/new": page(() => import("../pages/categories/NewCategory")),
      "/categories/:id": page(() => import("../pages/categories/CategoryPage")),
    },
    actions: [{ id: "newCategory", to: "/categories/new", needs: "catalog.write" }],
  },
  {
    id: "brands",
    group: "catalog",
    path: "/brands",
    icon: Award,
    needs: "catalog.read",
    pages: {
      "/brands": page(() => import("../pages/brands/BrandList")),
      "/brands/:id": page(() => import("../pages/brands/BrandPage")),
    },
  },
  {
    id: "options",
    group: "catalog",
    path: "/options",
    icon: Ruler,
    needs: "catalog.read",
    pages: {
      "/options": page(() => import("../pages/options/OptionList")),
      "/options/new": page(() => import("../pages/options/NewOption")),
      "/options/:id": page(() => import("../pages/options/OptionPage")),
    },
    actions: [{ id: "newOption", to: "/options/new", needs: "catalog.write" }],
  },
  {
    id: "attributes",
    group: "catalog",
    path: "/attributes",
    icon: ListChecks,
    needs: "catalog.read",
    pages: {
      "/attributes": page(() => import("../pages/attributes/AttributeList")),
      "/attributes/new": page(() => import("../pages/attributes/NewAttribute")),
      "/attributes/:id": page(() => import("../pages/attributes/AttributePage")),
    },
    actions: [{ id: "newAttribute", to: "/attributes/new", needs: "catalog.write" }],
  },
  {
    id: "orders",
    group: "sales",
    path: "/orders",
    icon: ShoppingBag,
    needs: "order.read",
    pages: {
      "/orders": page(() => import("../pages/orders/OrderList")),
      "/orders/:id": page(() => import("../pages/orders/OrderPage")),
    },
  },
  {
    id: "stock",
    group: "sales",
    path: "/stock",
    icon: Warehouse,
    needs: "stock.read",
    pages: { "/stock": page(() => import("../pages/stock/StockPage")) },
  },
  {
    id: "promotions",
    group: "sales",
    path: "/promotions",
    icon: BadgePercent,
    needs: "promotion.read",
    pages: {
      "/promotions": page(() => import("../pages/promotions/PromotionList")),
      "/promotions/new": page(() => import("../pages/promotions/NewPromotion")),
      "/promotions/:id": page(() => import("../pages/promotions/PromotionPage")),
    },
    actions: [{ id: "newPromotion", to: "/promotions/new", needs: "promotion.write" }],
  },
  {
    id: "selling",
    group: "sales",
    path: "/selling",
    icon: Truck,
    needs: "store.read",
    pages: { "/selling": page(() => import("../pages/selling/SellingPage")) },
  },
  {
    id: "themes",
    group: "look",
    path: "/themes",
    icon: Palette,
    needs: "content.read",
    pages: {
      "/themes": page(() => import("../pages/themes/ThemesPage")),
      "/themes/:code/files": page(() => import("../pages/themes/ThemeFiles")),
    },
  },
  {
    id: "blocks",
    group: "look",
    path: "/blocks",
    icon: LayoutTemplate,
    needs: "content.read",
    pages: {
      "/blocks": page(() => import("../pages/content/BlocksPage")),
      "/blocks/:kind": page(() => import("../pages/content/BlockEditor")),
    },
  },
  {
    id: "pages",
    group: "look",
    path: "/pages",
    icon: FileText,
    needs: "content.read",
    pages: {
      "/pages": page(() => import("../pages/content/PageList")),
      "/pages/new": page(() => import("../pages/content/NewPage")),
      "/pages/:id": page(() => import("../pages/content/PageEdit")),
    },
    actions: [{ id: "newPage", to: "/pages/new", needs: "content.write" }],
  },
  {
    id: "menus",
    group: "look",
    path: "/menus",
    icon: ListTree,
    needs: "content.read",
    pages: { "/menus": page(() => import("../pages/content/MenuPage")) },
  },
  {
    id: "words",
    group: "look",
    path: "/words",
    icon: Languages,
    needs: "content.read",
    pages: { "/words": page(() => import("../pages/content/WordsPage")) },
  },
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
    id: "taxes",
    group: "shop",
    path: "/taxes",
    icon: Percent,
    needs: "setting.read",
    pages: { "/taxes": page(() => import("../pages/taxes/TaxesPage")) },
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
    id: "mail",
    group: "system",
    path: "/mail",
    icon: Mail,
    needs: "setting.read",
    byStore: true,
    pages: { "/mail": page(() => import("../pages/mail/MailPage")) },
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
