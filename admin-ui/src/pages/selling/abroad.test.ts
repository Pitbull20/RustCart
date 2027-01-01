import { expect, test } from "vitest";
import { exampleOf } from "./abroad";

test("the example adds up whatever is chosen", () => {
  for (const tax of ["home", "none"]) {
    for (const price of ["price", "net"]) {
      const { unknown, other } = exampleOf(tax, price);
      for (const [x, percent] of [
        [unknown, tax === "home" ? 20 : 0],
        [other, 23],
      ] as const) {
        expect(Number(x.tax) + Number(x.left)).toBeCloseTo(Number(x.pays));
        expect(Number(x.left) * (1 + percent / 100)).toBeCloseTo(Number(x.pays), 1);
      }
      // Either what the customer pays or what is left stays as it was.
      expect(price === "net" ? other.left : other.pays).toBe(price === "net" ? "100" : "120");
    }
  }
});
