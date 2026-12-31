import { expect, test } from "vitest";
import { changed, same } from "./same";

test("compares data, not references", () => {
  expect(same({ a: [1, { b: null }] }, { a: [1, { b: null }] })).toBe(true);
  expect(same({ a: undefined }, {})).toBe(false);
  expect(same([], {})).toBe(false);
  expect(same([1, 2], [2, 1])).toBe(false);
});
test("sends only what was touched", () => {
  expect(changed({ name: "B", domains: ["x"], note: "" }, { name: "A", domains: ["x"], note: "" })).toEqual({ name: "B" });
});
