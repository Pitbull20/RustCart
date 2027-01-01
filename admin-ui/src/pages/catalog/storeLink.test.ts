import { expect, test } from "vitest";
import type { StoreView } from "../../api/client.gen";
import { addressChanges, readAddresses } from "./addresses";
import { canOpen, type Here, pageLink, prefixIn, storeLink } from "./storeLink";

const store = (id: string, domains: string[] = [], locales = ["uk"]): StoreView => ({
  id,
  code: id,
  name: id,
  status: "live",
  domains,
  locales,
  default_locale: locales[0] ?? "uk",
  currencies: ["UAH"],
  default_currency: "UAH",
  timezone: "UTC",
  show_prices_with_tax: true,
  tax_rounding: "line",
});
const here: Here = { protocol: "http:", port: "8080", origin: "http://admin.example:8080" };

test("only edited addresses are sent, and an emptied one is made anew", () => {
  const base = readAddresses({ uk: "chai", pl: "herbata" }, ["uk", "en", "de"]);
  expect(base).toEqual({ uk: "chai", en: "", de: "" });
  expect(addressChanges(base, base)).toEqual({});
  expect(addressChanges({ ...base, uk: "", en: " tea " }, base)).toEqual({ uk: null, en: "tea" });
  expect(addressChanges({ ...base, uk: "chorny-chai" }, base)).toEqual({ uk: "chorny-chai" });
});

test("a store with domains is opened at the first of them, with the scheme and the port of the admin panel", () => {
  const shop = store("b", ["tea.example", "www.tea.example"], ["uk", "pt-BR"]);
  expect(storeLink(shop, "uk", "chai", here)).toBe("http://tea.example:8080/chai");
  expect(storeLink(shop, "pt-BR", "cha", here)).toBe("http://tea.example:8080/pt-br/cha");
  expect(storeLink(shop, "uk", "", { ...here, port: "" })).toBe("http://tea.example/");
  expect(storeLink(shop, "pt-BR", "", { ...here, port: "" })).toBe("http://tea.example/pt-br/");
  expect(storeLink(store("a"), "uk", "чай", here)).toBe("http://admin.example:8080/%D1%87%D0%B0%D0%B9");
});

test("of stores without domains only the oldest can be opened", () => {
  const [first, second, other] = [store("1"), store("2"), store("0", ["x.example"])];
  const all = [second, first, other];
  expect(all.map((s) => canOpen(s, all))).toEqual([false, true, true]);
});

test("a page is opened in the oldest store that has it, in a language of that store", () => {
  const addresses = { uk: "chai", en: "tea" };
  const all = [store("2", ["two.example"], ["en"]), store("1", ["one.example"], ["uk", "en"]), store("3")];
  const link = (stores: string[], language = "uk") => pageLink({ stores, addresses }, all, language, here);
  expect(link(["1", "2"])).toBe("http://one.example:8080/chai");
  expect(link(["1"], "en")).toBe("http://one.example:8080/en/tea");
  expect(link(["2"]), "the store speaks only English").toBe("http://two.example:8080/tea");
  expect(link(["1"], "de"), "a language the store does not speak").toBe("http://one.example:8080/chai");
  expect(link([])).toBeNull();
  expect(pageLink({ stores: ["3", "4"], addresses: {} }, all, "uk", here), "no address yet").toBeNull();
  const translated = pageLink({ stores: ["3"], addresses: { uk: "chai" } }, [store("3", [], ["uk", "en"])], "en", here);
  expect(translated, "no text in this language").toBe("http://admin.example:8080/en/chai");
});

test("the prefix of a field follows the store where the thing is", () => {
  const all = [store("1", [], ["en", "uk"])];
  expect(prefixIn(["1"], all, "en", "uk")).toBe("/");
  expect(prefixIn(["1"], all, "uk", "uk")).toBe("/uk/");
  expect(prefixIn([], all, "uk", "uk")).toBe("/");
  expect(prefixIn([], all, "en", "uk")).toBe("/en/");
});
