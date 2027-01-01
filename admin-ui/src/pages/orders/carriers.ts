// One way of delivery is nearly always one delivery service, and nobody wants to type its name twenty times a day.
const STORED = "rustcart.carriers";

function all(): Record<string, string> {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(STORED) ?? "{}");
    return kept && typeof kept === "object" ? (kept as Record<string, string>) : {};
  } catch {
    return {};
  }
}
export const carrierFor = (way: string): string => String(all()[way] ?? "");
export function rememberCarrier(way: string, carrier: string) {
  if (carrier && carrierFor(way) !== carrier) localStorage.setItem(STORED, JSON.stringify({ ...all(), [way]: carrier }));
}
