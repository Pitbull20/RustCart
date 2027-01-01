import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { digitsOf, fromMinor } from "./money";

test("the smallest units become an amount", () => {
  expect(fromMinor(172020, "UAH")).toBe("1720.20");
  expect(fromMinor(5, "UAH")).toBe("0.05");
  expect(fromMinor(0, "EUR")).toBe("0.00");
  expect(fromMinor(-1250, "EUR")).toBe("-12.50");
  expect(fromMinor(1999, "JPY")).toBe("1999");
  expect(fromMinor(1, "KWD")).toBe("0.001");
});

const reference = join(import.meta.dirname, "../../../crates/rc-db/migrations/0002_reference.sql");
test.skipIf(!existsSync(reference))("currencies have as many digits as on the server", () => {
  const table = readFileSync(reference, "utf8").split("INSERT INTO country")[0] ?? "";
  const known = [...table.matchAll(/\('([A-Z]{3})', (\d)\)/g)].map(([, code = "", digits]) => [code, Number(digits)] as const);
  expect(known.length).toBeGreaterThan(100);
  expect(known.filter(([code, digits]) => digitsOf(code) !== digits)).toEqual([]);
});
