// The server counts orders in the smallest units of a currency: 172020 is 1720.20 UAH and 172020 JPY.

/**
 * How many digits after the point a currency has, by ISO 4217 as on the server. The browser is no help here: it knows
 * how amounts are usually written, and for some currencies that is without the fraction that they do have.
 */
const DIGITS: Record<number, string> = {
  0: "BIF CLP DJF GNF ISK JPY KMF KRW PYG RWF UGX VND VUV XAF XOF XPF",
  3: "BHD IQD JOD KWD LYD OMR TND",
};
export const digitsOf = (currency: string): number =>
  Number(Object.keys(DIGITS).find((d) => DIGITS[Number(d)]?.split(" ").includes(currency)) ?? 2);

/** `172020` of UAH → `1720.20`. */
export function fromMinor(minor: number, currency: string): string {
  const digits = digitsOf(currency);
  const all = String(Math.abs(minor)).padStart(digits + 1, "0");
  const whole = all.slice(0, all.length - digits);
  return (minor < 0 ? "-" : "") + (digits ? `${whole}.${all.slice(-digits)}` : whole);
}
