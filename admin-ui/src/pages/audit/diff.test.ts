import { expect, test } from "vitest";
import { readDiff } from "./diff";

test("reads every way the server describes a change", () => {
  expect(readDiff({ name: { from: "A", to: "B" }, domains: ["x"] })).toEqual([
    { field: "name", kind: "changed", from: "A", to: "B" },
    { field: "domains", kind: "value", value: ["x"] },
  ]);
  expect(readDiff({ name: "Manager", from: ["a", "b"], to: ["b", "c"] })).toEqual([
    { field: "name", kind: "value", value: "Manager" },
    { field: "permissions", kind: "list", added: ["c"], removed: ["a"] },
  ]);
  expect(readDiff({ from: "1.0.0", to: "1.1.0", state: "active" })).toEqual([
    { field: "state", kind: "value", value: "active" },
    { field: "version", kind: "changed", from: "1.0.0", to: "1.1.0" },
  ]);
  // Here it is a field of its own: the sender of letters.
  expect(readDiff({ from: { from: null, to: "a@b.c" }, port: { from: 25, to: null } })).toEqual([
    { field: "port", kind: "changed", from: 25, to: null },
    { field: "sender", kind: "changed", from: null, to: "a@b.c" },
  ]);
  expect(readDiff({})).toEqual([]);
});
test("what was empty and stays empty is not a change", () => {
  const diff = { summary: { from: null, to: "" }, media: { from: null, to: [] }, name: { from: null, to: "Чай" } };
  expect(readDiff(diff)).toEqual([{ field: "name", kind: "changed", from: null, to: "Чай" }]);
});
