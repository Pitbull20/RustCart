import type { Lang, Messages } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { same } from "../../lib/same";

/** The part of JSON Schema that a form can be built from. */
export interface Schema {
  type?: string | string[];
  title?: string;
  "x-title"?: Record<string, string>;
  description?: string;
  "x-description"?: Record<string, string>;
  /** The value is stored encrypted and never leaves the server. */
  "x-secret"?: boolean;
  /** A text of several lines. */
  "x-multiline"?: boolean;
  enum?: unknown[];
  default?: unknown;
  properties?: Record<string, Schema>;
  required?: string[];
  items?: Schema;
  minimum?: number;
  maximum?: number;
  exclusiveMinimum?: number;
  exclusiveMaximum?: number;
  minLength?: number;
  maxLength?: number;
  minItems?: number;
  maxItems?: number;
  pattern?: string;
}
export type Kind = "secret" | "choice" | "text" | "number" | "flag" | "list" | "group" | "json";
/**
 * What is being typed: the same shape as the value, but numbers, choices and JSON are texts, because a half-typed number
 * is not a number yet. A secret is `undefined` until it is touched, and `null` when it is to be removed.
 */
export type Draft = unknown;

export function kindOf(s: Schema): Kind {
  if (s["x-secret"]) return "secret";
  if (s.enum) return "choice";
  // `["string", "null"]` is a usual way to say "may be empty".
  const types = [s.type].flat().filter((x) => x !== "null");
  switch (types.length === 1 ? types[0] : undefined) {
    case "string":
      return "text";
    case "integer":
    case "number":
      return "number";
    case "boolean":
      return "flag";
    case "array":
      return s.items ? "list" : "json";
    case "object":
      return s.properties ? "group" : "json";
    default:
      return "json";
  }
}
const translated = (texts: Record<string, string> | undefined, plain: string | undefined, lang: Lang) => texts?.[lang] ?? plain;
export const titleOf = (s: Schema, name: string, lang: Lang) => translated(s["x-title"], s.title, lang) ?? name;
export const hintOf = (s: Schema, lang: Lang) => translated(s["x-description"], s.description, lang);
/**
 * The server keeps the schema in a form that forgets the order of properties, but not of `required`. So the required
 * ones go first, the way the author has listed them, and the rest follow.
 */
export function propertiesOf(s: Schema): [string, Schema][] {
  const all = s.properties ?? {};
  const first = (s.required ?? []).filter((k) => k in all);
  return [...first, ...Object.keys(all).filter((k) => !first.includes(k))].map((k) => [k, all[k] ?? {}]);
}
export const join = (path: string, name: string | number) => (path ? `${path}.${name}` : String(name));

export function toDraft(s: Schema, value: unknown = s.default): Draft {
  switch (kindOf(s)) {
    case "secret":
      // The server keeps secret only the fields at the top; one inside of a group comes back as it is and must not get lost.
      return value;
    case "flag":
      return value === true;
    case "list":
      return Array.isArray(value) ? value.map((v) => toDraft(s.items ?? {}, v)) : [];
    case "group": {
      const have = (typeof value === "object" && value) || {};
      return Object.fromEntries(propertiesOf(s).map(([k, p]) => [k, toDraft(p, (have as Record<string, unknown>)[k])]));
    }
    case "json":
      return value === undefined ? "" : JSON.stringify(value, null, 2);
    default:
      return value == null ? "" : String(value);
  }
}

/** In many languages a comma separates the fraction, and spaces the thousands. */
const numberOf = (text: string) =>
  Number(
    text
      .trim()
      .replace(/[\s\u00a0]/g, "")
      .replace(",", "."),
  );

/** The value for the server; `undefined` means the field was left empty. */
export function readDraft(s: Schema, draft: Draft): unknown {
  switch (kindOf(s)) {
    case "flag":
    case "secret":
      return draft;
    case "list":
      return (draft as Draft[]).map((d) => readDraft(s.items ?? {}, d) ?? null);
    case "group": {
      const have = draft as Record<string, Draft>;
      const filled = propertiesOf(s).flatMap(([k, p]) => {
        const v = readDraft(p, have[k]);
        return v === undefined ? [] : [[k, v]];
      });
      return filled.length ? Object.fromEntries(filled) : undefined;
    }
    case "number":
      return (draft as string).trim() ? numberOf(draft as string) : undefined;
    case "choice":
      return s.enum?.find((v) => String(v) === draft);
    case "json":
      return (draft as string).trim() ? JSON.parse(draft as string) : undefined;
    default:
      return draft === "" ? undefined : draft;
  }
}

/** Only the fields that have to be sent. `null` removes a value. */
export function editsOf(schema: Schema, draft: Draft, saved: Record<string, unknown>): Record<string, unknown> {
  const now = (readDraft(schema, draft) ?? {}) as Record<string, unknown>;
  const edits: Record<string, unknown> = {};
  for (const [k, p] of propertiesOf(schema)) {
    if (kindOf(p) === "secret") {
      if (now[k] !== undefined) edits[k] = now[k];
    } else if (!same(now[k], saved[k])) edits[k] = now[k] ?? null;
  }
  return edits;
}

type Texts = Messages["modules"];
/** Mistakes that can be explained better here than by the server. Patterns are left to it: they come from a stranger, and a bad one can hang the page. */
export function mistakes(
  s: Schema,
  draft: Draft,
  t: Messages,
  show: (n: number) => string,
  path = "",
  required = false,
): FieldErrors {
  const m = t.modules;
  const empty = draft === "" || (typeof draft === "string" && !draft.trim());
  const fail = (text: string | false | undefined): FieldErrors => (text ? { [path]: text } : {});
  switch (kindOf(s)) {
    case "group":
      return Object.assign(
        {},
        ...propertiesOf(s).map(([k, p]) =>
          mistakes(p, (draft as Record<string, Draft>)[k], t, show, join(path, k), s.required?.includes(k)),
        ),
      );
    case "list": {
      const items = draft as Draft[];
      const inside = items.map((d, i) => mistakes(s.items ?? {}, d, t, show, join(path, i), true));
      const few = items.length < (s.minItems ?? 0) && m.tooFew(s.minItems ?? 0);
      const many = items.length > (s.maxItems ?? Number.POSITIVE_INFINITY) && m.tooMany(s.maxItems ?? 0);
      return Object.assign(fail(few || many), ...inside);
    }
    case "secret":
    case "flag":
      return {};
    case "json":
      if (empty) return fail(required && t.codes.errors.required);
      try {
        JSON.parse(draft as string);
        return {};
      } catch {
        return fail(m.badJson);
      }
    case "number":
      return fail(empty ? required && t.codes.errors.required : wrongNumber(s, numberOf(draft as string), m, show));
    default: {
      if (empty) return fail(required && t.codes.errors.required);
      const length = [...(draft as string)].length;
      if (kindOf(s) === "text" && length < (s.minLength ?? 0)) return fail(m.tooShort(s.minLength ?? 0));
      return fail(kindOf(s) === "text" && length > (s.maxLength ?? Number.POSITIVE_INFINITY) && m.tooLong(s.maxLength ?? 0));
    }
  }
}
function wrongNumber(s: Schema, n: number, m: Texts, show: (n: number) => string): string | undefined {
  if (!Number.isFinite(n)) return m.badNumber;
  if ([s.type].flat().includes("integer") && !Number.isInteger(n)) return m.badInteger;
  if (s.minimum !== undefined && n < s.minimum) return m.atLeast(show(s.minimum));
  if (s.maximum !== undefined && n > s.maximum) return m.atMost(show(s.maximum));
  if (s.exclusiveMinimum !== undefined && n <= s.exclusiveMinimum) return m.moreThan(show(s.exclusiveMinimum));
  if (s.exclusiveMaximum !== undefined && n >= s.exclusiveMaximum) return m.lessThan(show(s.exclusiveMaximum));
}

/** The description of a field by the path from an error, for example `zones.0.countries.1`. */
export function schemaAt(s: Schema, path: string): Schema | undefined {
  return path.split(".").reduce<Schema | undefined>((at, step) => at?.properties?.[step] ?? at?.items, s);
}
