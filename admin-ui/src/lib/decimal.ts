// Prices and weights are decimal strings from the field to the database. A JavaScript number would turn 0.1 + 0.2
// into 0.30000000000000004, and somebody would pay for it.

/** `1 234,50` → `1234.50`. `null` if it is not a number, or is below zero. */
export function plain(typed: string): string | null {
  let s = typed.replace(/[\s'’]/g, "");
  const [comma, dot] = [s.lastIndexOf(","), s.lastIndexOf(".")];
  // Of two different signs the last one separates the fraction, and the other one thousands.
  if (comma >= 0 && dot >= 0) s = s.replaceAll(comma > dot ? "." : ",", "");
  s = s.replace(",", ".");
  if (!/^(\d+\.?\d*|\.\d+)$/.test(s)) return null;
  const [whole = "", fraction = ""] = s.split(".");
  return (whole.replace(/^0+(?=\d)/, "") || "0") + (fraction && `.${fraction}`);
}

/** Digits after the point that mean something: 2 in `1.250`. */
export const places = (n: string) => (n.split(".")[1] ?? "").replace(/0+$/, "").length;

/** An exact number: `units` divided by ten to the power of `scale`. */
interface Exact {
  units: bigint;
  scale: number;
}
function exact(n: string): Exact {
  const [whole = "", fraction = ""] = n.split(".");
  return { units: BigInt(whole + fraction), scale: fraction.length };
}
const ten = (power: number) => 10n ** BigInt(power);

export function compare(a: string, b: string): number {
  const [x, y] = [exact(a), exact(b)];
  const difference = x.units * ten(y.scale) - y.units * ten(x.scale);
  return difference === 0n ? 0 : difference > 0n ? 1 : -1;
}
export const isZero = (n: string) => exact(n).units === 0n;

function text({ units, scale }: Exact): string {
  const digits = String(units).padStart(scale + 1, "0");
  const fraction = digits.slice(digits.length - scale).replace(/0+$/, "");
  return digits.slice(0, digits.length - scale) + (scale && fraction ? `.${fraction}` : "");
}

/** `a` without `b`, which is not more than `a`. */
export function subtract(a: string, b: string): string {
  const [x, y] = [exact(a), exact(b)];
  return text({ units: x.units * ten(y.scale) - y.units * ten(x.scale), scale: x.scale + y.scale });
}

/**
 * Whether rounding has turned a change of the price upside down: ten per cent off 4.40 rounded to tens is nothing, and
 * off 6.00 it is 10.00. The server does not touch such prices.
 */
export const isTooCoarse = (before: string, after: string, percent: string) =>
  (isZero(after) && !isZero(before)) || (percent.startsWith("-") ? compare(after, before) > 0 : compare(after, before) < 0);

/** `percent` more than `n` (less if it is negative), rounded to the nearest multiple of `step`; a half goes up. */
export function changeBy(n: string, percent: string, step: string): string {
  const sign = percent.startsWith("-") ? -1n : 1n;
  const [value, p, s] = [exact(n), exact(percent.replace("-", "")), exact(step)];
  const over = value.units * (100n * ten(p.scale) + sign * p.units) * ten(s.scale);
  const under = ten(value.scale) * ten(p.scale) * 100n * s.units;
  const steps = (2n * over + under) / (2n * under);
  return text({ units: steps * s.units, scale: s.scale });
}
