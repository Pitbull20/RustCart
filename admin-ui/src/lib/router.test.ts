import { beforeAll, expect, test, vi } from "vitest";

let match: typeof import("./router").match;
beforeAll(async () => {
  // The module listens to the browser from the moment it is loaded.
  vi.stubGlobal("window", { addEventListener() {} });
  vi.stubGlobal("history", { state: null });
  ({ match } = await import("./router"));
});

test("matches addresses with parameters", () => {
  expect(match("/", "/")).toEqual({});
  expect(match("/staff/:id", "/staff/42")).toEqual({ id: "42" });
  expect(match("/modules/:id/:tab", "/modules/acme.x/log/")).toEqual({ id: "acme.x", tab: "log" });
  expect(match("/staff/:id", "/staff")).toBeNull();
  expect(match("/staff", "/stores")).toBeNull();
  expect(match("/x/:id", "/x/%D0%BA%2F")).toEqual({ id: "к/" });
  expect(match("/x/:id", "/x/%E0%A4%A")).toBeNull();
});
