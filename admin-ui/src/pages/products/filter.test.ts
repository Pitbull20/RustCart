import { expect, test } from "vitest";
import { ANY, addressOf, conditions, countOf, readFilter } from "./filter";

test("the filter survives the way through the address", () => {
  const f = { ...ANY, q: "чай & кава", status: "draft", category: "none", sort: "name" as const };
  const address = addressOf(f, "abc");
  expect(readFilter(new URLSearchParams(address.split("?")[1]))).toEqual(f);
  expect(address).toContain("cursor=abc");
  expect(addressOf(ANY)).toBe("/products");
  expect(readFilter(new URLSearchParams("sort=whatever")).sort).toBe("newest");
});
test("the server gets only what is set", () => {
  expect(conditions({ ...ANY, q: "  ", category: "none" })).toEqual({ uncategorized: true });
  expect(conditions({ ...ANY, q: " чай ", category: "c1", sort: "name" })).toEqual({ q: "чай", category: "c1" });
  expect(countOf({ ...ANY, q: "чай", brand: "b", store: "s", uses: "u" })).toBe(3);
});
test("subcategories are left out only of a real category", () => {
  const f = { ...ANY, category: "c1", direct: true, uses: "size" };
  expect(addressOf(f)).toBe("/products?category=c1&direct=true&uses=size");
  expect(readFilter(new URLSearchParams("category=c1&direct=true&uses=size"))).toEqual(f);
  expect(conditions(f)).toEqual({ category: "c1", direct: true, uses: "size" });
  expect(readFilter(new URLSearchParams("category=none&direct=true")).direct).toBe(false);
  expect(conditions({ ...ANY, category: "none", direct: true })).toEqual({ uncategorized: true });
});
