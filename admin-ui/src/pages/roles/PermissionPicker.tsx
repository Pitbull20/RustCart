import { useQuery } from "@tanstack/react-query";
import type { ModuleView, PermissionView } from "../../api/client.gen";
import { modulesQuery, permissionsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { localized, type Messages, useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import { CheckField, FieldError } from "../../ui/Field";
import { Loaded } from "../../ui/Page";
import { type Manifest, moduleName } from "../modules/manifest";
import css from "./PermissionPicker.module.css";

type Group = keyof Messages["team"]["roles"]["groups"];
/** Where to look for a right. What is not listed goes to "Other", so a new right of the server is never lost. */
const groups: [Group, string[]][] = [
  ["team", ["staff.read", "staff.write", "api_client.write"]],
  ["catalog", ["catalog.read", "catalog.write", "price.write"]],
  [
    "sales",
    [
      "order.read",
      "order.write",
      "payment.write",
      "stock.read",
      "stock.write",
      "promotion.read",
      "promotion.write",
      "checkout.write",
    ],
  ],
  ["look", ["content.read", "content.write", "theme.write"]],
  ["shop", ["store.read", "store.write", "tax.write", "media.read", "media.write"]],
  ["settings", ["setting.read", "setting.write", "secret.write"]],
  ["modules", ["module.read", "module.manage"]],
  ["system", ["system.read", "system.manage", "audit.read"]],
];
const placed = new Set(groups.flatMap(([, keys]) => keys));
/** Changing something you cannot see is impossible, so the right to see comes along. */
const includes: Record<string, string[]> = {
  "staff.write": ["staff.read"],
  "api_client.write": ["staff.read"],
  "store.write": ["store.read"],
  "tax.write": ["setting.read"],
  "catalog.write": ["catalog.read"],
  "price.write": ["catalog.read", "catalog.write"],
  // Things in the stock are found by their sections and names.
  "stock.read": ["catalog.read"],
  "stock.write": ["stock.read", "catalog.read"],
  // An order is of some store.
  "order.read": ["store.read"],
  "order.write": ["order.read", "store.read"],
  "payment.write": ["order.read", "store.read"],
  // Ways of delivery belong to a store, and each of them to a tax class of the catalogue.
  "checkout.write": ["store.read", "catalog.read"],
  // A promotion is for products and categories, and lives in stores.
  "promotion.read": ["store.read", "catalog.read"],
  "promotion.write": ["promotion.read", "store.read", "catalog.read"],
  // Menus and blocks are made of categories, products and pictures of a store.
  "content.read": ["store.read", "catalog.read", "media.read"],
  "content.write": ["content.read", "store.read", "catalog.read", "media.read"],
  "theme.write": ["content.read", "store.read", "catalog.read", "media.read"],
  "media.write": ["media.read"],
  "setting.write": ["setting.read"],
  "secret.write": ["setting.read"],
  "module.manage": ["module.read"],
  "system.manage": ["system.read", "setting.read"],
};
const MODULE = "module:";

interface Props {
  value: string[];
  onChange: (value: string[]) => void;
  error?: string;
  /** Keys of integrations cannot have rights of modules. */
  withModules?: boolean;
  disabled?: boolean;
}

export function PermissionPicker({ value, onChange, error, withModules, disabled }: Props) {
  const { t, lang } = useI18n();
  const can = useCan();
  const all = useQuery(permissionsQuery);
  const modules = useQuery({ ...modulesQuery, enabled: withModules && can("module.read") });

  const toggle = (key: string, on: boolean) => {
    onChange(on ? [...new Set([...value, key, ...(includes[key] ?? [])])] : value.filter((k) => k !== key));
  };
  const line = (key: string, label: string, strong: boolean, hint?: string) => {
    const mine = can(key);
    return (
      <CheckField
        key={key}
        label={
          <>
            {label}
            {strong && <span className={css.strong}>{t.team.roles.strong}</span>}
          </>
        }
        hint={hint ?? (mine ? undefined : t.team.roles.notYours)}
        value={value.includes(key)}
        // A right that cannot be given can still be taken away.
        disabled={disabled || (!mine && !value.includes(key))}
        onChange={(on) => toggle(key, on)}
      />
    );
  };
  return (
    <Loaded query={all}>
      {(known) => (
        <div className={css.groups}>
          <p className="small soft">{t.team.roles.strongHint}</p>
          {coreGroups(known).map(([group, list]) => (
            <fieldset key={group} className={css.group}>
              <legend>{t.team.roles.groups[group]}</legend>
              {list.map((p) => line(p.key, named(t.codes.permissions, p.key), p.strong))}
            </fieldset>
          ))}
          {withModules &&
            moduleGroups(known, value).map(([id, keys]) => {
              const module = modules.data?.find((m) => m.id === id);
              return (
                <fieldset key={id} className={css.group}>
                  <legend>{t.team.roles.ofModule(module ? moduleName(module, lang) : id)}</legend>
                  {keys.map(({ key, right, active }) =>
                    line(
                      key,
                      pageTitle(module, right, lang) ?? t.team.roles.moduleRight(right),
                      false,
                      active ? undefined : t.team.roles.moduleOff,
                    ),
                  )}
                </fieldset>
              );
            })}
          <FieldError>{error}</FieldError>
        </div>
      )}
    </Loaded>
  );
}

function coreGroups(known: PermissionView[]): [Group, PermissionView[]][] {
  const core = known.filter((p) => !p.key.startsWith(MODULE));
  const other = core.filter((p) => !placed.has(p.key)).map((p) => p.key);
  return [...groups, ["other", other] as [Group, string[]]]
    .map(([group, keys]): [Group, PermissionView[]] => [group, keys.flatMap((k) => core.filter((p) => p.key === k))])
    .filter(([, list]) => list.length);
}

/** Rights of modules by module, with those that a role still has although the module is off. */
function moduleGroups(known: PermissionView[], chosen: string[]) {
  const active = new Set(known.map((p) => p.key));
  const keys = [...new Set([...active, ...chosen])].filter((k) => k.startsWith(MODULE)).sort();
  const byModule = Map.groupBy(keys, (k) => k.split(":")[1] ?? "");
  return [...byModule].map(
    ([id, list]) =>
      [id, list.map((key) => ({ key, right: key.slice(MODULE.length + id.length + 1), active: active.has(key) }))] as const,
  );
}
function pageTitle(module: ModuleView | undefined, right: string, lang: Parameters<typeof localized>[1]) {
  const manifest = module?.manifest as Manifest | undefined;
  return localized(manifest?.admin?.page?.find((p) => p.permission === right)?.title, lang);
}
