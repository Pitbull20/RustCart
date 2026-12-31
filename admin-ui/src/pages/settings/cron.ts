/** The schedules that a person can choose without knowing what cron is. */
export type Simple = { mode: "off" } | { mode: "daily"; time: string } | { mode: "weekly"; time: string; day: number };

const two = (n: string) => n.padStart(2, "0");

/** `null` means the schedule is more complex than that. */
export function parseCron(cron: string): Simple | null {
  if (!cron.trim()) return { mode: "off" };
  const m = /^(\d{1,2}) (\d{1,2}) \* \* (\*|[0-6])$/.exec(cron.trim());
  if (!m) return null;
  const [, minute = "", hour = "", day = ""] = m;
  if (Number(minute) > 59 || Number(hour) > 23) return null;
  const time = `${two(hour)}:${two(minute)}`;
  return day === "*" ? { mode: "daily", time } : { mode: "weekly", time, day: Number(day) };
}

export function writeCron(s: Simple): string {
  if (s.mode === "off") return "";
  const [hour = 0, minute = 0] = s.time.split(":").map(Number);
  return `${minute} ${hour} * * ${s.mode === "weekly" ? s.day : "*"}`;
}
