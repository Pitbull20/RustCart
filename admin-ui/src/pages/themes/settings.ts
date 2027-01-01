/** Fields of the form as `theme.toml` describes them. */
export type Setting = {
  name: string;
  label: Record<string, string>;
  hint?: Record<string, string>;
} & (
  | { kind: "color"; default: string; on?: string[] }
  | { kind: "choice"; default: string; choices: { value: string; label: Record<string, string>; css?: string }[] }
  | { kind: "number"; default: number; min: number; max: number; unit: string }
  | { kind: "switch"; default: boolean }
  | { kind: "text"; default: string }
  | { kind: "picture" }
);
export type Value = string | number | boolean | null;
export type Values = Record<string, Value>;

export const defaultOf = (s: Setting): Value => (s.kind === "picture" ? null : s.default);
/** What is in force: own values on top of the defaults. */
export const effective = (settings: Setting[], own: Values): Values =>
  Object.fromEntries(settings.map((s) => [s.name, own[s.name] ?? defaultOf(s)]));
/** Only what differs from the defaults, so that an update of the theme can improve the rest. */
export const ownOf = (settings: Setting[], values: Values): Values =>
  Object.fromEntries(settings.filter((s) => values[s.name] !== defaultOf(s)).map((s) => [s.name, values[s.name] ?? null]));

function luminance(color: string): number {
  const parts = [1, 3, 5].map((at) => {
    const c = Number.parseInt(color.slice(at, at + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * (parts[0] ?? 0) + 0.7152 * (parts[1] ?? 0) + 0.0722 * (parts[2] ?? 0);
}
/** From 1 to 21, by the rules of WCAG. */
export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}
/** Ordinary text has to be at least this far from what is behind it. */
export const ENOUGH = 4.5;
/** Names of colours on which letters of this one would be hard to read. */
export function unreadable(s: Setting, values: Values): string[] {
  if (s.kind !== "color") return [];
  const own = String(values[s.name]);
  return (s.on ?? []).filter((other) => typeof values[other] === "string" && contrast(own, String(values[other])) < ENOUGH);
}
