import { expect, test } from "vitest";
import { editLine, type LineDraft, linesOf, placeOf, readLines } from "./menu";

const line = (key: string, children: LineDraft[] = []): LineDraft => ({ key, label: {}, target: { kind: "home" }, children });
const menu = [line("a"), line("b", [line("c"), line("d", [line("e")])])];

test("a line is found, changed and removed at any depth", () => {
  expect(placeOf(menu, "e")).toBe("items.1.children.1.children.0");
  expect(placeOf(menu, "x")).toBeNull();
  const changed = editLine(menu, "e", (x) => ({ ...x, label: { uk: "Є" } }));
  expect(changed[1]?.children[1]?.children[0]?.label).toEqual({ uk: "Є" });
  expect(changed[0], "what has not been touched stays the same object").toBe(menu[0]);
  expect(
    placeOf(
      editLine(menu, "d", () => null),
      "e",
    ),
  ).toBeNull();
});
test("a menu survives the trip through the form", () => {
  const given = [{ label: { uk: "Дім" }, target: { kind: "home" as const }, children: [] }];
  expect(linesOf(readLines(given))).toEqual(given);
  expect(readLines(given), "read twice, it has not been changed").toEqual(readLines(given));
});
