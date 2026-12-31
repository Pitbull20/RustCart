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
  expect(readDiff({})).toEqual([]);
});
