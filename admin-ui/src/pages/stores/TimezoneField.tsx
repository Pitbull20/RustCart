import { useMemo } from "react";
import { useI18n } from "../../i18n";
import { SelectField } from "../../ui/Field";

/** Browsers still offer the old spelling of some names. */
const renamed: Record<string, string> = {
  "Europe/Kiev": "Europe/Kyiv",
  "Asia/Calcutta": "Asia/Kolkata",
  "Asia/Saigon": "Asia/Ho_Chi_Minh",
};
const modern = (zone: string) => renamed[zone] ?? zone;

export const localTimezone = () => modern(Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC");

function offset(zone: string): string {
  const parts = new Intl.DateTimeFormat("en", { timeZone: zone, timeZoneName: "shortOffset" }).formatToParts();
  return parts.find((p) => p.type === "timeZoneName")?.value ?? "";
}

const ALL = ["UTC", ...Intl.supportedValuesOf("timeZone").map(modern)];

export function TimezoneField(p: { name: string; value: string; onChange: (v: string) => void; error?: string }) {
  const { t } = useI18n();
  const value = modern(p.value);
  // The server may know a zone that this browser does not.
  const known = ALL.includes(value);
  const regions = useMemo(() => {
    const zones = [...new Set(ALL)].sort().map((id) => ({ id, name: `${id.replaceAll("_", " ")} (${offset(id)})` }));
    return [...Map.groupBy(zones, ({ id }) => (id.includes("/") ? (id.split("/")[0] ?? "") : "UTC"))];
  }, []);
  return (
    <SelectField {...p} value={value} label={t.shop.stores.timezone} hint={t.shop.stores.timezoneHint}>
      {!known && <option value={value}>{value}</option>}
      {regions.map(([region, zones]) => (
        <optgroup key={region} label={region}>
          {zones.map((z) => (
            <option key={z.id} value={z.id}>
              {z.name}
            </option>
          ))}
        </optgroup>
      ))}
    </SelectField>
  );
}
