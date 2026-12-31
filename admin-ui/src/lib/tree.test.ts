import { expect, test } from "vitest";
import { branchOf, dropAt, moved, nextTo, pathOf, placeOf, rowsOf, stepOf, type Tree, treeOf, withParents } from "./tree";

/** Напої [ Чай [ Зелений, Чорний ], Кава ], Посуд [ Чашки ] */
const tree = treeOf([
  { id: "drinks" },
  { id: "dishes", parent_id: null },
  { id: "tea", parent_id: "drinks" },
  { id: "coffee", parent_id: "drinks" },
  { id: "cups", parent_id: "dishes" },
  { id: "green", parent_id: "tea" },
  { id: "black", parent_id: "tea" },
]);
const all = () => true;
const picture = (t: Tree) => rowsOf(t, all).map((r) => "-".repeat(r.depth) + r.id);

test("lines go in the order of the tree", () => {
  expect(picture(tree)).toEqual(["drinks", "-tea", "--green", "--black", "-coffee", "dishes", "-cups"]);
  expect(rowsOf(tree, (id) => id === "drinks").map((r) => r.id)).toEqual(["drinks", "tea", "coffee", "dishes"]);
  expect(rowsOf(tree, all, withParents(tree, ["black", "dishes"])).map((r) => r.id)).toEqual([
    "drinks",
    "tea",
    "black",
    "dishes",
  ]);
  expect(pathOf(tree, "green").map((x) => x.id)).toEqual(["drinks", "tea", "green"]);
  expect(branchOf(tree, "tea")).toEqual(["tea", "green", "black"]);
});

test("arrows move a branch, and it stops at the edges", () => {
  const go = (t: Tree, id: string, step: Parameters<typeof stepOf>[2]) => {
    const to = stepOf(t, id, step);
    return to && moved(t, id, to);
  };
  expect(go(tree, "tea", "up")).toBeNull();
  const down = go(tree, "tea", "down");
  expect(down && picture(down)).toEqual(["drinks", "-coffee", "-tea", "--green", "--black", "dishes", "-cups"]);
  const into = down && go(down, "tea", "in");
  expect(into && picture(into)).toEqual(["drinks", "-coffee", "--tea", "---green", "---black", "dishes", "-cups"]);
  const out = go(tree, "tea", "out");
  expect(out && picture(out)).toEqual(["drinks", "-coffee", "tea", "-green", "-black", "dishes", "-cups"]);
  expect(out && [nextTo(out, "tea"), nextTo(out, "dishes")]).toEqual(["dishes", null]);
  expect(go(tree, "drinks", "out")).toBeNull();
  // The original has not changed.
  expect(placeOf(tree, "tea")).toEqual({ parent: "drinks", index: 0 });
});

test("a branch cannot go deeper than the server allows", () => {
  const chain = treeOf([
    ...Array.from({ length: 9 }, (_, n) => ({ id: `n${n}`, parent_id: n ? `n${n - 1}` : null })),
    { id: "a", parent_id: "n7" },
    { id: "b", parent_id: "a" },
  ]);
  expect(stepOf(chain, "a", "in")).toBeNull();
});

test("the pointer chooses the level in a gap", () => {
  const rows = rowsOf(tree, all).filter((r) => r.id !== "cups");
  // Between "black" and "coffee": a neighbour of either of them.
  expect(dropAt(tree, "cups", rows, 4, 2)).toEqual({ parent: "tea", index: 2 });
  expect(dropAt(tree, "cups", rows, 4, 1)).toEqual({ parent: "drinks", index: 1 });
  expect(dropAt(tree, "cups", rows, 4, 0), "not above the line below").toEqual({ parent: "drinks", index: 1 });
  expect(dropAt(tree, "cups", rows, 4, 9), "at most one level deeper").toEqual({ parent: "black", index: 0 });
  expect(dropAt(tree, "cups", rows, 0, 3)).toEqual({ parent: null, index: 0 });
  expect(dropAt(tree, "cups", rows, 6, 0), "at the very end").toEqual({ parent: null, index: 2 });
  expect(dropAt(tree, "cups", rows, 6, 1)).toEqual({ parent: "dishes", index: 0 });
});
