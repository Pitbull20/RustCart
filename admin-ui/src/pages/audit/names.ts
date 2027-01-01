import { useQuery } from "@tanstack/react-query";
import type { AuditRecord } from "../../api/client.gen";
import {
  attributesQuery,
  brandsQuery,
  categoriesQuery,
  modulesQuery,
  optionsQuery,
  productQuery,
  rolesQuery,
  staffQuery,
  storesQuery,
  taxesQuery,
} from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { nameIn } from "../../lib/describe";
import { moduleName } from "../modules/manifest";
import { roleName } from "../roles/names";

export type NameOf = (id: string) => string;
type Named = readonly [string, string];
/** The first half of an identifier that has no name: enough to tell two of them apart. */
const UUID = /^([0-9a-f]{8}-[0-9a-f]{4})-[0-9a-f-]{22}$/;
const CATALOGUE = ["product", "category", "brand", "option", "attribute"];

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
/** What the thing was called when the record was made: a text, or names by language, before the change or after it. */
function nameInDiff(diff: Record<string, unknown>, lang: string): string {
  const said = (v: unknown): string => {
    if (typeof v === "string") return v;
    if (!isRecord(v)) return "";
    if ("to" in v || "from" in v) return said(v.to) || said(v.from);
    const names = Object.entries(v).map(([l, x]) => [l, String((isRecord(x) ? x.name : x) ?? "")]);
    return nameIn(Object.fromEntries(names), lang);
  };
  // An order is called by its number.
  return said(diff.name) || said(diff.translations) || said(diff.label) || said(diff.number);
}

/**
 * Records keep only identifiers. Names come from the lists that this person may see anyway, and for what has been
 * deleted already — from older records, where the name is a part of the change.
 */
export function useNames(records: AuditRecord[], target?: { kind: string; id: string }): NameOf {
  const { t, lang } = useI18n();
  const can = useCan();
  const team = { enabled: can("staff.read") };
  const catalogue = { enabled: can("catalog.read") && records.some((r) => CATALOGUE.includes(r.target_kind ?? "")) };
  const staff = useQuery({ ...staffQuery, ...team });
  const roles = useQuery({ ...rolesQuery, ...team });
  const stores = useQuery({ ...storesQuery, enabled: can("store.read") });
  const taxed = records.some((r) => r.target_kind?.startsWith("tax_"));
  const taxes = useQuery({ ...taxesQuery, enabled: can("setting.read") && taxed });
  const modules = useQuery({ ...modulesQuery, enabled: can("module.read") });
  const brands = useQuery({ ...brandsQuery, ...catalogue });
  const categories = useQuery({ ...categoriesQuery, ...catalogue });
  const options = useQuery({ ...optionsQuery, ...catalogue });
  const attributes = useQuery({ ...attributesQuery, ...catalogue });
  // There may be a hundred thousand products, so only the one that the page is about.
  const product = useQuery({ ...productQuery(target?.id ?? ""), enabled: catalogue.enabled && target?.kind === "product" });

  const label = (x: { id: string; label: Record<string, string> }): Named => [x.id, nameIn(x.label, lang)];
  const names = new Map<string, string>([
    ...records.flatMap((r): Named[] => (r.target_id && r.diff ? [[r.target_id, nameInDiff(r.diff, lang)]] : [])),
    ...(staff.data ?? []).map((x): Named => [x.id, x.name]),
    ...(roles.data ?? []).map((x): Named => [x.id, roleName(x, t)]),
    ...(stores.data ?? []).map((x): Named => [x.id, x.name]),
    ...[...(taxes.data?.rates ?? []), ...(taxes.data?.classes ?? [])].map((x): Named => [x.id, x.name]),
    ...(modules.data ?? []).map((x): Named => [x.id, moduleName(x, lang)]),
    ...(brands.data ?? []).map((x): Named => [x.id, x.name]),
    ...(categories.data ?? []).map((x): Named => [x.id, nameIn(x.names, lang)]),
    ...(options.data ?? []).flatMap((x) => [label(x), ...x.values.map(label)]),
    ...(attributes.data ?? []).flatMap((x) => [label(x), ...x.choices.map(label)]),
    ...(product.data ? [[product.data.id, nameInDiff({ translations: product.data.translations }, lang)] as const] : []),
  ]);
  const settings: Record<string, string> = {
    "core.security": t.system.settings.security,
    "core.backup": t.system.settings.backup,
    "core.audit": t.system.settings.audit,
    "core.mail": t.mail.title,
    "core.trial": t.selling.payments.trial,
  };
  return (id) => names.get(id) || settings[id] || names.get(id.replace(/^module\./, "")) || id.replace(UUID, "$1…");
}
