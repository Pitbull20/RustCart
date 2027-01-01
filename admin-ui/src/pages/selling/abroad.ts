interface Sums {
  pays: string;
  tax: string;
  left: string;
}
/** A product for 120 with a tax of 20 % inside: the amounts are counted once here, as `away` of `tax.rs` does it. */
const SAME: Sums = { pays: "120", tax: "20", left: "100" };

/** What comes of it in a country without rates and in one with 23 %, by the rules that are chosen. */
export function exampleOf(tax: string, price: string): { unknown: Sums; other: Sums } {
  const net = price === "net";
  const free: Sums = net ? { pays: "100", tax: "0", left: "100" } : { pays: "120", tax: "0", left: "120" };
  return {
    unknown: tax === "none" ? free : SAME,
    other: net ? { pays: "123", tax: "23", left: "100" } : { pays: "120", tax: "22.44", left: "97.56" },
  };
}
