import { expect, test } from "vitest";
import { catchUp, changed, merge, mergeLists, same } from "./same";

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
test("what is typed while it is being saved stays", () => {
  const sent = { name: "Чай ", note: "", rows: [{ key: "new", id: null as string | null, price: "1" }] };
  const saved = { name: "Чай", note: "", rows: [{ key: "7", id: "7" as string | null, price: "1.00" }] };
  // Nothing has been typed: it is as the server has written it down.
  expect(catchUp(sent, structuredClone(sent), saved)).toBe(saved);
  expect(catchUp(sent, { ...sent, note: "Свіжий" }, saved)).toEqual({ ...saved, note: "Свіжий" });
});
test("an item that has just been saved is not made twice", () => {
  const row = (key: string, price: string, id: string | null = null) => ({ key, id, price });
  const lists = (base: { rows: ReturnType<typeof row>[] }, mine: typeof base, theirs: typeof base) => ({
    rows: mergeLists(base.rows, mine.rows, theirs.rows),
  });
  const sent = { rows: [row("a", "1", "a"), row("new", "2")] };
  const now = { rows: [row("a", "1", "a"), row("new", "25"), row("newer", "3")] };
  const saved = { rows: [row("a", "1", "a"), row("b", "2", "b")] };
  expect(catchUp(sent, now, saved, lists)).toEqual({ rows: [row("a", "1", "a"), row("b", "25", "b"), row("newer", "3")] });
  expect(catchUp(sent, now, saved)).toEqual({ rows: [row("a", "1", "a"), row("b", "25", "b"), row("newer", "3")] });
});
