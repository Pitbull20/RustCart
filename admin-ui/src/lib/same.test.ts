import { expect, test } from "vitest";
import { changed, merge, mergeLists, same } from "./same";

test("compares data, not references", () => {
  expect(same({ a: [1, { b: null }] }, { a: [1, { b: null }] })).toBe(true);
  expect(same({ a: undefined }, {})).toBe(false);
  expect(same([], {})).toBe(false);
  expect(same([1, 2], [2, 1])).toBe(false);
});
test("sends only what was touched", () => {
  expect(changed({ name: "B", domains: ["x"], note: "" }, { name: "A", domains: ["x"], note: "" })).toEqual({ name: "B" });
});
test("edits of two people come together", () => {
  const base = { texts: { uk: { name: "Чай", summary: "" }, en: { name: "Tea", summary: "" } }, tags: ["a"], old: 1 };
  const mine = { texts: { uk: { name: "Чай чорний", summary: "" }, en: { name: "Tea", summary: "" } }, tags: ["a", "b"], old: 1 };
  const theirs = { texts: { uk: { name: "Чай!", summary: "Смачний" }, en: { name: "Black tea", summary: "" } }, tags: ["a"] };
  expect(merge<object>(base, mine, theirs)).toEqual({
    texts: { uk: { name: "Чай чорний", summary: "Смачний" }, en: { name: "Black tea", summary: "" } },
    tags: ["a", "b"],
  });
});
test("lists come together by their items", () => {
  const item = (key: string, price: string, id: string | null = key) => ({ key, id, price });
  const base = [item("a", "1"), item("b", "2"), item("c", "3"), item("d", "4")];
  const mine = [item("b", "20"), item("a", "1"), item("new", "9", null), item("c", "30")];
  const theirs = [item("a", "10"), item("b", "2"), item("d", "4"), item("e", "5")];
  expect(mergeLists(base, mine, theirs)).toEqual([
    item("b", "20"),
    item("a", "10"),
    item("new", "9", null),
    // They have deleted it, but I have just set the price.
    item("c", "30", null),
    // "d" is deleted by me, "e" is added by them.
    item("e", "5"),
  ]);
});
