import type { ModuleBlock } from "../../api/client.gen";
import type { Messages } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { mistakes, readDraft, type Schema, toDraft } from "../modules/schema";
import type { Slots } from "./blocks";

// Blocks that modules offer. What their settings are only the schema of the module knows.

export type Settings = Record<string, unknown>;

/** Settings are always a group, even if the author has not said so. */
export const schemaOf = (offered: ModuleBlock | undefined): Schema => {
  const schema = (offered?.settings_schema ?? {}) as Schema;
  return { ...schema, type: "object", properties: schema.properties ?? {} };
};
/** What a new block begins with. */
export const startOf = (offered: ModuleBlock): Settings => {
  const schema = schemaOf(offered);
  return (readDraft(schema, toDraft(schema)) as Settings | undefined) ?? {};
};
/** What is wrong with the settings of every block of a module, by the same paths as those of the server. */
export function checkModules(slots: Slots, offered: ModuleBlock[], t: Messages, show: (n: number) => string): FieldErrors {
  const all = Object.entries(slots).flatMap(([slot, blocks]) =>
    blocks.flatMap(({ content: c }, n) => {
      const known = c.kind === "module" && offered.find((o) => o.module === c.module && o.block === c.block);
      if (!known) return [];
      const schema = schemaOf(known);
      return Object.entries(mistakes(schema, toDraft(schema, c.settings ?? {}), t, show, `slots.${slot}.${n}.settings`));
    }),
  );
  return Object.fromEntries(all);
}
