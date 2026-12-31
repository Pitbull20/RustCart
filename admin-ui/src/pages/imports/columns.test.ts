import { expect, test } from "vitest";
import { format } from "../../i18n/format";
import uk from "../../i18n/uk";
import { cellOf, csvOf, meaningOf, sampleOf } from "./columns";

test("columns are named in words", () => {
  const f = format("uk");
  expect(meaningOf("sku", uk, f)).toBe("Артикул");
  expect(meaningOf("name:en", uk, f)).toBe("Назва, англійська");
  expect(meaningOf("price:EUR", uk, f)).toBe("Ціна, EUR");
  expect(meaningOf("address:uk", uk, f)).toBe("Адреса сторінки, українська");
  expect(meaningOf("attribute:material:uk", uk, f)).toBe("Характеристика, material, uk");
  expect(meaningOf("something_new", uk, f)).toBe("something_new");
});
test("a file survives what people write in cells", () => {
  expect(
    csvOf([
      ["a", 'say "hi"'],
      ["x;y", "two\nlines"],
    ]),
  ).toBe('\ufeffa;"say ""hi"""\r\n"x;y";"two\nlines"\r\n');
  const lines = sampleOf(uk.imports).trim().split("\r\n");
  expect(new Set(lines.map((l) => l.replaceAll(/"[^"]*"/g, "").split(";").length)).size, "equal lines").toBe(1);
});
test("a line with a mistake can be imported again", () => {
  expect(cellOf("price:UAH", "1.234")).toBe("1.2340");
  expect(cellOf("price:UAH", "0.125")).toBe("0.125");
  expect(cellOf("weight_g", "1234.5")).toBe("1234.5");
  expect(cellOf("name:uk", "=1+1")).toBe("'=1+1");
  expect(cellOf("sku", "1.234"), "not a number").toBe("1.234");
  expect([cellOf("brand", ""), cellOf("brand", undefined), cellOf("brand", "-")]).toEqual(["-", "", "'-"]);
});
