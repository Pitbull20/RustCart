import { expect, test } from "vitest";
import { uuid } from "./uuid";

test("ids look like those of the browser and do not repeat", () => {
  const all = Array.from({ length: 1000 }, uuid);
  expect(all.every((id) => /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(id))).toBe(true);
  expect(new Set(all).size).toBe(1000);
});
