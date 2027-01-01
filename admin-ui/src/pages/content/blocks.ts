import type { Block, BlockContent } from "../../api/client.gen";
import type { FieldErrors } from "../../lib/form";
import { uuid } from "../../lib/uuid";

export type Slots = Record<string, Block[]>;
export type BlockKind = BlockContent["kind"];
/** Those that need no module. */
export type OwnKind = Exclude<BlockKind, "module">;
export const KINDS: OwnKind[] = ["slides", "products", "categories", "text"];

export function newBlock(kind: OwnKind): Block {
  const content: Record<OwnKind, BlockContent> = {
    text: { kind: "text", html: {} },
    slides: { kind: "slides", slides: [] },
    products: { kind: "products", title: {}, source: { kind: "newest" }, limit: 8 },
    categories: { kind: "categories", title: {}, ids: [] },
  };
  return { id: uuid(), content: content[kind] };
}
/** Every place of the theme is there, and nothing else: a place that the theme does not have any more is not shown. */
export const readSlots = (places: string[], slots: Slots): Slots => Object.fromEntries(places.map((p) => [p, slots[p] ?? []]));

/** Mistakes that can be seen without the server: a place where something had to be chosen. */
export function checkSlots(slots: Slots, required: string): FieldErrors {
  const out: FieldErrors = {};
  const need = (at: string, target: object | null | undefined) => {
    if (target && "id" in target && !target.id) out[at] = required;
  };
  for (const [slot, all] of Object.entries(slots)) {
    for (const [n, { content: c }] of all.entries()) {
      const at = `slots.${slot}.${n}`;
      if (c.kind === "products") need(`${at}.source.id`, c.source);
      if (c.kind === "slides") for (const [i, s] of c.slides.entries()) need(`${at}.slides.${i}.link`, s.link);
    }
  }
  return out;
}
/** The language of the field that a mistake is in. */
export const languageOf = (field: string): string | undefined => /\.(?:title|alt|text|html)\.([\w-]+)$/.exec(field)?.[1];
/** The language to open so that a mistake can be seen: the present one if it has any, or if none has. */
export function wrongLanguage(errors: FieldErrors, now: string): string {
  const wrong = Object.keys(errors).flatMap((k) => languageOf(k) ?? []);
  return wrong.includes(now) ? now : (wrong[0] ?? now);
}
/** After a click on one of the languages: an empty list means all of them, and nobody is hidden from everybody. */
export function toggleLocale(chosen: string[], all: string[], language: string, on: boolean): string[] {
  const now = on ? [...chosen, language] : (chosen.length ? chosen : all).filter((l) => l !== language);
  if (!all.some((l) => now.includes(l))) return chosen;
  return all.every((l) => now.includes(l)) ? [] : now;
}

/** `2027-01-31T10:00` in the field of a browser is the time of the person, and the server speaks UTC. */
export const toLocal = (at: string | null | undefined): string => {
  if (!at) return "";
  const d = new Date(at);
  return new Date(d.getTime() - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
};
export const fromLocal = (text: string): string | null => (text ? new Date(text).toISOString() : null);
