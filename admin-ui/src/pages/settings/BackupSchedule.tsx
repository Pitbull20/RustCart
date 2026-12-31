import { useState } from "react";
import { useI18n } from "../../i18n";
import { Callout } from "../../ui/Callout";
import { SelectField, TextField } from "../../ui/Field";
import { parseCron, type Simple, writeCron } from "./cron";

const MODES = ["daily", "weekly", "custom", "off"] as const;
type Mode = (typeof MODES)[number];
const DEFAULT_TIME = "03:30";

/** The same moment by the clock of the person: the server thinks in UTC, people do not. */
function local(time: string, locale: string): string {
  const [h = 0, m = 0] = time.split(":").map(Number);
  const at = new Date();
  at.setUTCHours(h, m, 0, 0);
  return at.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });
}
/** 4 January 2026 was a Sunday, and in cron the week starts with it. */
const weekday = (day: number, locale: string) => new Date(2026, 0, 4 + day).toLocaleDateString(locale, { weekday: "long" });

export function BackupSchedule({ value, onChange, error }: { value: string; onChange: (cron: string) => void; error?: string }) {
  const { t, lang } = useI18n();
  const s = t.system.settings;
  // A schedule typed by hand may happen to be a simple one; the field must not disappear while it is being typed.
  const [byHand, setByHand] = useState(false);
  const simple = byHand ? null : parseCron(value);
  const mode: Mode = simple?.mode ?? "custom";
  const time = simple && simple.mode !== "off" ? simple.time : DEFAULT_TIME;
  const put = (next: Simple) => onChange(writeCron(next));

  const choose = (next: string) => {
    setByHand(next === "custom");
    if (next === "daily") put({ mode: "daily", time });
    if (next === "weekly") put({ mode: "weekly", time, day: 0 });
    if (next === "off") put({ mode: "off" });
    if (next === "custom" && !value) onChange("30 3 * * *");
  };
  return (
    <>
      <SelectField label={s.when} value={mode} onChange={choose}>
        {MODES.map((m) => (
          <option key={m} value={m}>
            {s.modes[m]}
          </option>
        ))}
      </SelectField>
      {!value.trim() && <Callout tone="warn">{s.offWarning}</Callout>}
      {simple?.mode === "weekly" && (
        <SelectField label={s.weekday} value={String(simple.day)} onChange={(day) => put({ ...simple, day: Number(day) })}>
          {/* Monday first, as in most of the world. */}
          {[1, 2, 3, 4, 5, 6, 0].map((d) => (
            <option key={d} value={d}>
              {weekday(d, lang)}
            </option>
          ))}
        </SelectField>
      )}
      {simple && simple.mode !== "off" && (
        <TextField
          type="time"
          label={s.time}
          hint={s.timeHint(local(time, lang))}
          value={time}
          // An emptied field gives an empty text; the last good time stays.
          onChange={(at) => at && put({ ...simple, time: at })}
        />
      )}
      {mode === "custom" && (
        <TextField label={s.cron} hint={s.cronHint} error={error} mono value={value} onChange={onChange} spellCheck={false} />
      )}
    </>
  );
}
