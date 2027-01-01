import { expect, test } from "vitest";
import { changeBy, compare, isTooCoarse, isZero, places, plain, subtract } from "./decimal";

test("numbers are read as people write them", () => {
  const cases: [string, string | null][] = [
    ["149,90", "149.90"],
    ["1 234,50", "1234.50"],
    ["1\u00a0234.5", "1234.5"],
    ["1,234.50", "1234.50"],
    ["1.234,50", "1234.50"],
    ["007", "7"],
    [",5", "0.5"],
    ["0", "0"],
    ["5.", "5"],
    ["", null],
    ["-5", null],
    ["12 грн", null],
    ["1,2,3", null],
    ["1e5", null],
    ["9999999999999.999999", "9999999999999.999999"],
  ];
  for (const [typed, expected] of cases) expect(plain(typed), typed).toBe(expected);
});

test("numbers are compared exactly", () => {
  expect(compare("0.1", "0.10")).toBe(0);
  expect(compare("9007199254740993", "9007199254740992")).toBe(1);
  expect(compare("9.99", "10")).toBe(-1);
  expect([places("1.250"), places("1"), places("1.0")]).toEqual([2, 0, 0]);
  expect([isZero("0.00"), isZero("0.01")]).toEqual([true, false]);
});

// The same cases as in the test of the server: the example that is shown must be what is going to happen.
test("prices follow the formula of the server", () => {
  expect(changeBy("149.90", "-10", "0.01")).toBe("134.91");
  expect(changeBy("149.90", "-10", "1")).toBe("135");
  expect(changeBy("100", "5.5", "0.5")).toBe("105.5");
  expect(changeBy("10", "0", "0.01")).toBe("10");
  expect(changeBy("0.05", "-10", "0.01")).toBe("0.05");
  expect(changeBy("3", "-50", "1")).toBe("2");
  expect(changeBy("1234", "10", "100")).toBe("1400");
});

test("rounding must not turn a discount into a rise", () => {
  const coarse = (n: string, percent: string, step: string) => isTooCoarse(n, changeBy(n, percent, step), percent);
  expect(coarse("4.40", "-10", "10")).toBe(true);
  expect(coarse("6.00", "-10", "10")).toBe(true);
  expect(coarse("14", "5", "10")).toBe(true);
  expect(coarse("96", "-10", "10")).toBe(false);
  expect(coarse("100", "1", "10"), "stays as it was").toBe(false);
  expect(coarse("0", "-10", "1")).toBe(false);
});

test("what is left is exact", () => {
  expect([subtract("3", "1"), subtract("0.3", "0.1"), subtract("2", "2"), subtract("1.5", "0.25")]).toEqual([
    "2",
    "0.2",
    "0",
    "1.25",
  ]);
});
