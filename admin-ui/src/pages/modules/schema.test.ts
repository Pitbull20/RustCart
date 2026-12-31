import { expect, test } from "vitest";
import flatRate from "../../../../modules/flat-rate/settings.schema.json";
import en from "../../i18n/en";
import { editsOf, kindOf, mistakes, propertiesOf, readDraft, type Schema, schemaAt, titleOf, toDraft } from "./schema";

const schema: Schema = {
  type: "object",
  required: ["mode", "limit", "zones"],
  properties: {
    api_key: { type: "string", "x-secret": true },
    mode: { enum: ["fast", "cheap", 3], title: "Mode", "x-title": { uk: "Режим" } },
    limit: { type: "integer", minimum: 1, maximum: 10 },
    rate: { type: "number", exclusiveMinimum: 0 },
    on: { type: "boolean", default: true },
    sender: {
      type: "object",
      required: ["city"],
      properties: { city: { type: "string", minLength: 2 }, note: { type: "string" } },
    },
    zones: {
      type: "array",
      minItems: 1,
      items: { type: "object", properties: { to: { type: "array", items: { type: "string" } } } },
    },
    odd: { oneOf: [{ type: "string" }, { type: "number" }] } as Schema,
  },
};
const saved = { mode: 3, limit: 5, on: false, sender: { city: "Kyiv" }, zones: [{ to: ["UA"] }], odd: { a: 1 } };
const check = (draft: unknown) => mistakes(schema, draft, en, String);

test("knows what to draw", () => {
  const kinds = Object.fromEntries(Object.entries(schema.properties ?? {}).map(([k, p]) => [k, kindOf(p)]));
  const expected = {
    api_key: "secret",
    mode: "choice",
    limit: "number",
    rate: "number",
    on: "flag",
    sender: "group",
    zones: "list",
    odd: "json",
  };
  expect(kinds).toEqual(expected);
  expect(kindOf({ type: ["string", "null"] })).toBe("text");
  expect(titleOf(schema.properties?.mode ?? {}, "mode", "uk")).toBe("Режим");
  expect(titleOf(schema.properties?.mode ?? {}, "mode", "en")).toBe("Mode");
  expect(titleOf({}, "raw_name", "en")).toBe("raw_name");
});

test("required fields go first in the order of the author", () => {
  const all = { b: {}, a: {}, d: {}, c: {} };
  expect(propertiesOf({ properties: all, required: ["c", "a", "gone"] }).map(([k]) => k)).toEqual(["c", "a", "b", "d"]);
});

test("an untouched form changes nothing", () => {
  const draft = toDraft(schema, saved);
  expect(readDraft(schema, draft)).toEqual(saved);
  expect(editsOf(schema, draft, saved)).toEqual({});
  expect(check(draft)).toEqual({});
});

test("sends only what has changed", () => {
  const draft = {
    ...(toDraft(schema, saved) as object),
    limit: "7",
    rate: "1,5",
    sender: { city: "", note: "" },
    api_key: "s3cret",
  };
  expect(editsOf(schema, draft, saved)).toEqual({ limit: 7, rate: 1.5, sender: null, api_key: "s3cret" });
  // A secret that has not been touched is not mentioned at all, one to be removed is `null`.
  expect(editsOf(schema, { ...draft, api_key: undefined }, saved)).not.toHaveProperty("api_key");
  expect(editsOf(schema, { ...draft, api_key: null }, saved)).toMatchObject({ api_key: null });
});

test("defaults are shown and saved", () => {
  const draft = toDraft(schema, {}) as Record<string, unknown>;
  expect(draft.on).toBe(true);
  expect(editsOf(schema, draft, {})).toEqual({ on: true, zones: [] });
});

test("says what is wrong and where", () => {
  const draft = {
    ...(toDraft(schema, saved) as object),
    mode: "",
    limit: "11",
    rate: "0",
    sender: { city: "K", note: "" },
    zones: [{ to: [""] }],
    odd: "{",
  };
  expect(check(draft)).toEqual({
    mode: en.codes.errors.required,
    limit: en.modules.atMost("10"),
    rate: en.modules.moreThan("0"),
    "sender.city": en.modules.tooShort(2),
    "zones.0.to.0": en.codes.errors.required,
    odd: en.modules.badJson,
  });
  expect(check({ ...(toDraft(schema, saved) as object), limit: "1.5", zones: [] })).toEqual({
    limit: en.modules.badInteger,
    zones: en.modules.tooFew(1),
  });
  expect(check({ ...(toDraft(schema, saved) as object), limit: "five" })).toEqual({ limit: en.modules.badNumber });
});

test("finds the field an error of the server is about", () => {
  expect(schemaAt(schema, "zones.0.to.1")?.type).toBe("string");
  expect(schemaAt(schema, "sender.city")?.minLength).toBe(2);
  expect(schemaAt(schema, "nothing.here")).toBeUndefined();
});

test("understands a real module", () => {
  const values = { currency: "UAH", zones: [{ countries: ["UA"], price_minor: 7000, min_days: 1, max_days: 3 }] };
  const draft = toDraft(flatRate as Schema, values);
  expect(readDraft(flatRate as Schema, draft)).toEqual(values);
  expect(mistakes(flatRate as Schema, draft, en, String)).toEqual({});
});
