import { expect, test } from "vitest";
import { checkSlots, fromLocal, languageOf, newBlock, readSlots, toggleLocale, toLocal, wrongLanguage } from "./blocks";

test("time survives the trip to the field and back", () => {
  const at = "2027-01-31T10:00:00.000Z";
  expect(fromLocal(toLocal(at))).toBe(at);
  expect([toLocal(null), fromLocal("")]).toEqual(["", null]);
});
test("only places of the theme are shown", () => {
  const block = newBlock("text");
  expect(readSlots(["top", "bottom"], { top: [block], old: [block] })).toEqual({ top: [block], bottom: [] });
});
test("what has not been chosen is found before the server is asked", () => {
  const products = newBlock("products");
  const banner = newBlock("slides");
  const top = [
    { ...products, content: { ...products.content, source: { kind: "category", id: "" } } },
    { ...banner, content: { kind: "slides", slides: [{ media_id: "x" }, { media_id: "y", link: { kind: "page", id: "" } }] } },
  ] as Parameters<typeof checkSlots>[0][string];
  expect(checkSlots({ top }, "!")).toEqual({ "slots.top.0.source.id": "!", "slots.top.1.slides.1.link": "!" });
});
test("a mistake in another language opens that language", () => {
  const errors = { "slots.main.0.title.en": "!", "slots.main.1.source.id": "!" };
  expect(Object.keys(errors).map(languageOf)).toEqual(["en", undefined]);
  expect([wrongLanguage(errors, "uk"), wrongLanguage({ "slots.main.1.source.id": "!" }, "uk")]).toEqual(["en", "uk"]);
});
test("a block is always shown in some language", () => {
  const all = ["uk", "en"];
  expect(toggleLocale([], all, "en", false)).toEqual(["uk"]);
  expect(toggleLocale(["uk"], all, "uk", false)).toEqual(["uk"]);
  expect(toggleLocale(["uk"], all, "en", true)).toEqual([]);
  // One more language that the store does not speak now.
  expect(toggleLocale(["uk", "pl"], all, "en", true)).toEqual([]);
});
