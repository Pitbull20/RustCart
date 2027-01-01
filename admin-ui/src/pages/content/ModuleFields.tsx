import { useState } from "react";
import type { ModuleBlock, ModuleContent } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { same } from "../../lib/same";
import { FieldError } from "../../ui/Field";
import { SchemaField } from "../modules/SchemaFields";
import { type Draft, mistakes, propertiesOf, readDraft, toDraft } from "../modules/schema";
import { type Settings, schemaOf } from "./moduleBlocks";

interface Props {
  content: ModuleContent;
  /** `undefined` if the module is off or does not have this block any more. */
  offered: ModuleBlock | undefined;
  errors: FieldErrors;
  /** What the server calls these settings. */
  at: string;
  onChange: (settings: Settings) => void;
}
/** Settings of a block of a module: a form made of its schema. */
export function ModuleFields({ content, offered, errors, at, onChange }: Props) {
  const { t, f } = useI18n();
  const b = t.content.blocks;
  const schema = schemaOf(offered);
  const settings = (content.settings ?? {}) as Settings;
  const read = () => ({
    sent: settings,
    draft: toDraft(schema, settings),
  });
  // A half-typed number is not a value yet, so what is being typed lives here.
  const [typed, setTyped] = useState(read);
  if (!same(typed.sent, settings)) setTyped(read());
  if (!offered) return <p className="soft">{b.moduleOff(content.module)}</p>;
  const all = propertiesOf(schema);
  if (!all.length) return <p className="soft">{t.modules.noSettings}</p>;
  const draft = typed.draft as Record<string, Draft>;
  // What is empty may still be filled in, and it is the server that says so when it is time.
  const typedAt = (path: string) => path.split(".").reduce<unknown>((at, step) => (at as Settings | undefined)?.[step], draft);
  const wrong = Object.entries(mistakes(schema, draft, t, f.number)).filter(([path]) => {
    const value = typedAt(path);
    return typeof value === "string" ? value.trim() : !Array.isArray(value) || value.length;
  });
  const local = Object.fromEntries(wrong);
  const set = (key: string, value: Draft) => {
    const next = { ...draft, [key]: value };
    let sent = settings;
    try {
      sent = (readDraft(schema, next) as Settings | undefined) ?? {};
    } catch {
      // Half-typed JSON. The mistake is shown next to it, and the last good value stays.
    }
    setTyped({ sent, draft: next });
    if (!same(sent, settings)) onChange(sent);
  };
  return (
    <div className="stack">
      {all.map(([k, s]) => (
        <SchemaField
          key={k}
          schema={s}
          name={k}
          path={k}
          value={draft[k]}
          onChange={(v) => set(k, v)}
          errorOf={(path) => errors[`${at}.${path}`] ?? local[path]}
          required={schema.required?.includes(k)}
        />
      ))}
      <FieldError>{errors[at]}</FieldError>
    </div>
  );
}
