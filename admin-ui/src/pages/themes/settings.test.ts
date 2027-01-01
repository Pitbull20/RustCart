import { expect, test } from "vitest";
import { contrast, effective, ownOf, type Setting, unreadable } from "./settings";

const settings: Setting[] = [
  { name: "ink", label: {}, kind: "color", default: "#15181b", on: ["paper", "accent"] },
  { name: "paper", label: {}, kind: "color", default: "#ffffff" },
  { name: "accent", label: {}, kind: "color", default: "#ffd91a" },
  { name: "logo", label: {}, kind: "picture" },
];

test("contrast is counted as WCAG says", () => {
  expect(contrast("#000000", "#ffffff")).toBeCloseTo(21, 5);
  expect(contrast("#777777", "#ffffff")).toBeCloseTo(4.48, 2);
  expect(contrast("#ffffff", "#ffffff")).toBe(1);
});
test("only what differs from the theme is saved", () => {
  const values = effective(settings, { paper: "#eeeeee" });
  expect(values).toEqual({ ink: "#15181b", paper: "#eeeeee", accent: "#ffd91a", logo: null });
  expect(ownOf(settings, values)).toEqual({ paper: "#eeeeee" });
  expect(ownOf(settings, { ...values, paper: "#ffffff" })).toEqual({});
});
test("letters that cannot be read are noticed", () => {
  const [ink] = settings;
  if (!ink) throw new Error("no ink");
  expect(unreadable(ink, effective(settings, {}))).toEqual([]);
  expect(unreadable(ink, effective(settings, { ink: "#c9a400" }))).toEqual(["paper", "accent"]);
});
