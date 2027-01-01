import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import en from "./en";
import uk from "./uk";

// The types already guarantee that both languages have the same texts. What they cannot see is the server: here its
// source code is searched for every code that may reach the screen.
const crates = join(import.meta.dirname, "../../../crates");
const sources = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.isDirectory()) return e.name === "tests" ? [] : sources(join(dir, e.name));
    // What the cart says is read by customers, and the theme has words for it: see `shop/act.rs`.
    if (e.name === "cart.rs") return [];
    // Tests at the end of a file make up their own codes.
    return e.name.endsWith(".rs")
      ? [(readFileSync(join(dir, e.name), "utf8").split("#[cfg(test)]")[0] ?? "").replaceAll(/\s+/g, " ")]
      : [];
  });
const code = existsSync(crates) ? sources(crates).join("\n") : "";
const all = (pattern: RegExp) => [...new Set([...code.matchAll(pattern)].map((m) => m[1] ?? ""))].filter(Boolean).sort();
const missing = (codes: string[], texts: Record<string, unknown>) => codes.filter((c) => !(c in texts));

describe.skipIf(!code)("every code of the server has a text", () => {
  test("errors", () => {
    const codes = [
      ...all(/\b(?:invalid|conflict|in_use)\( ?"(\w+)"/g),
      ...all(/\bbad\( ?"(\w+)"/g),
      ...all(/\bcode: "(\w+)"/g),
      ...all(/"code": "(\w+)"/g),
      ...all(/out\.push\(\("(\w+)"/g),
      ...all(/Self::new\([^"()]*(?:\(\))?[^"()]*"(\w+)"/g),
      ...all(/Problem::forbidden\("(\w+)"/g),
      ...all(/AppError::\w+(?:\(_\)|\([^)]*\)| \{ \.\. \})? => "(\w+)"/g),
    ];
    // If the way of writing errors changes, this test must not start passing for nothing.
    expect(codes.length).toBeGreaterThan(95);
    expect(missing(codes, en.codes.errors)).toEqual([]);
  });
  test("rights", () => {
    const keys = all(/(?:#\[strong\] )?\b[A-Z]\w+ = "([a-z_]+\.[a-z_]+)",/g);
    expect(keys.length).toBeGreaterThan(14);
    expect(missing(keys, en.codes.permissions)).toEqual([]);
  });
  test("actions in the activity log", () => {
    const names = [
      ...all(/const NAME: &'static str = "([\w.]+)"/g),
      ...all(/(?:ctx\.audit|announce)\((?: ?ctx,)? ?"([\w.]+)"/g),
    ].filter((n) => n !== "wipe");
    expect(names.length).toBeGreaterThan(25);
    expect(missing(names, en.codes.actions)).toEqual([]);
    expect(missing(all(/ctx\.audit\([^;]*?Some\(\("(\w+)"/g), en.codes.targets)).toEqual([]);
    const ofCatalogue = all(/announce\([^;]*?\("(\w+)", /g);
    expect(ofCatalogue.length).toBeGreaterThan(4);
    expect(missing(ofCatalogue, en.codes.targets)).toEqual([]);
    const chosen = all(/if (?:given_id\.is_none\(\)|self\.id\.is_none\(\)|fresh) \{ "([\w.]+)"/g);
    expect(missing([...chosen, ...chosen.map((c) => c.replace("create", "update"))], en.codes.actions)).toEqual([]);
  });
  test("background work", () => {
    const kinds = [...all(/\.job\( ?"([\w.]+)"/g), ...all(/pub const [A-Z_]+: &str = "((?:catalog|core|module)\.\w+)"/g)]
      // The provider that only pretends is not a job, though it is named like one.
      .filter((k) => k !== "core.trial");
    expect(missing(kinds, en.codes.work)).toEqual([]);
  });
  test("abilities and permissions of modules", () => {
    const list = /CAPABILITIES: &\[&str\] = &\[(.*?)\]/.exec(code)?.[1] ?? "";
    const abilities = [...list.matchAll(/"([\w-]+)"/g)].map((m) => m[1] ?? "");
    expect(abilities.length).toBeGreaterThan(15);
    expect(missing(abilities, en.modules.capabilities)).toEqual([]);
    const access = all(/access\("(\w+)"/g).flatMap((k) => [`${k}:read`, `${k}:write`]);
    expect(access.length).toBeGreaterThan(5);
    expect(missing([...access, "kv", "db", "events", "customers.pii"], en.modules.asks)).toEqual([]);
  });
});

test("Ukrainian texts are really Ukrainian", () => {
  const texts = (o: object): string[] =>
    Object.values(o).flatMap((v) => (typeof v === "object" ? texts(v) : typeof v === "string" ? [v] : []));
  const foreign = texts(uk).filter((x) => x && (!/[а-щьюяєіїґ]/i.test(x) || /[ыэъё]/i.test(x)));
  expect(foreign).toEqual([]);
});
test("texts agree with numbers", () => {
  expect([1, 2, 5, 11, 21, 1.5].map(uk.team.roles.members)).toEqual([
    "1 людина",
    "2 людини",
    "5 людей",
    "11 людей",
    "21 людина",
    "1,5 людини",
  ]);
  expect([1, 2].map(en.team.roles.members)).toEqual(["1 person", "2 people"]);
});
