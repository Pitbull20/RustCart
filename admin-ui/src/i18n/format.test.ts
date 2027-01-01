import { expect, test } from "vitest";
import { format } from "./format";

test("days close to now are called by their names", () => {
  const f = format("uk");
  const now = new Date(2027, 0, 2, 0, 30);
  expect(f.when(new Date(2027, 0, 2, 0, 5), now)).toMatch(/^сьогодні, /);
  expect(f.when(new Date(2027, 0, 1, 23, 50), now)).toMatch(/^учора, /);
  expect(f.when(new Date(2026, 11, 31, 23, 50), now)).toMatch(/2026/);
  expect(f.when(new Date(2027, 0, 1, 9, 0), new Date(2027, 2, 1))).not.toMatch(/2027/);
});
test("sums of orders are in the smallest units", () => {
  const f = format("en");
  expect([f.minor(172020, "USD"), f.minor(45400, "USD"), f.minor(1999, "JPY")]).toEqual(["$1,720.20", "$454", "¥1,999"]);
  // The browser would write dinars without the fraction, and somebody would owe a half of one.
  expect([f.minor(630750, "RSD"), f.money("12.5", "RSD"), f.money("0.125", "USD")]).toEqual([
    "RSD\u00a06,307.50",
    "RSD\u00a012.50",
    "$0.125",
  ]);
});
