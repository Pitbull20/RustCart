import { ImagePlus, Plus, X } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useCallback, useState } from "react";
import { useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { Button, IconButton } from "../../ui/Button";
import { FieldError, TextField } from "../../ui/Field";
import { Picture } from "../../ui/Picture";
import { Sortable } from "../../ui/Sortable";
import { MediaPicker } from "../files/MediaPicker";
import { useCatalog } from "./Catalog";
import css from "./ValuesField.module.css";
import { hasName, newValue, splitNames, type ValueDraft } from "./values";

type Update = (change: (all: ValueDraft[]) => ValueDraft[], at?: string) => void;
interface Props {
  label: string;
  /** What the field is called by the server: mistakes come as `values.3.label.uk`. */
  name: string;
  value: ValueDraft[];
  /** Should be stable: there may be a thousand lines. */
  update: Update;
  errors: FieldErrors;
  lang: string;
  look?: "swatch" | "image";
  disabled: boolean;
}

/** Values in their order, with names in the language chosen above. */
export function ValuesField({ label, name, value, update, errors, lang, look, disabled }: Props) {
  const { t } = useI18n();
  const o = t.catalog.options;
  const { main_language: main } = useCatalog();
  const [text, setText] = useState("");
  const [picturing, setPicturing] = useState<string | null>(null);

  const edit = useCallback(
    (key: string, change: Partial<ValueDraft>, at?: string) =>
      update((all) => all.map((v) => (v.key === key ? { ...v, ...change } : v)), at),
    [update],
  );
  const row = useCallback(
    ({ item: v, index, handle }: { item: ValueDraft; index: number; handle: ReactNode }) => {
      const at = `${name}.${index}`;
      const mistakes = Object.entries(errors).filter(([k]) => k === at || k.startsWith(`${at}.`));
      const own = v.label[lang] ?? "";
      const known = own || v.label[main] || o.value(index + 1);
      return (
        <>
          <div className={css.row}>
            {handle}
            {look === "swatch" && (
              <input
                type="color"
                disabled={disabled}
                aria-label={o.color(known)}
                title={v.swatch ?? o.noColor}
                data-empty={!v.swatch || undefined}
                value={v.swatch ?? "#ffffff"}
                onChange={(e) => edit(v.key, { swatch: e.target.value }, at)}
              />
            )}
            {look === "image" && (
              <button
                type="button"
                className={css.picture}
                disabled={disabled}
                aria-label={o.picture(known)}
                onClick={() => setPicturing(v.key)}
              >
                {v.media_id ? <Picture id={v.media_id} /> : <ImagePlus size={18} aria-hidden="true" />}
              </button>
            )}
            <input
              className={css.input}
              aria-label={o.value(index + 1)}
              aria-invalid={mistakes.length > 0 || undefined}
              aria-describedby={mistakes.length ? `${v.key}-mistake` : undefined}
              autoComplete="off"
              disabled={disabled}
              placeholder={v.label[main]}
              value={own}
              onChange={(e) => edit(v.key, { label: { ...v.label, [lang]: e.target.value } }, at)}
              onKeyDown={noSubmit}
            />
            {!disabled && (
              <IconButton
                label={t.controls.remove(known)}
                icon={X}
                // Numbers of all the lines below change, so old mistakes would point to wrong ones.
                onClick={() => update((all) => all.filter((x) => x.key !== v.key), name)}
              />
            )}
          </div>
          {mistakes.length > 0 && <FieldError id={`${v.key}-mistake`}>{mistakes[0]?.[1]}</FieldError>}
        </>
      );
    },
    [name, errors, lang, main, look, disabled, edit, update, t, o],
  );

  const add = () => {
    const fresh = splitNames(text).filter((n) => !value.some((v) => hasName(v.label, n)));
    if (fresh.length) update((all) => [...all, ...fresh.map((n) => newValue(lang, n))]);
    setText("");
  };
  return (
    <div className="stack">
      <FieldError>{errors[name]}</FieldError>
      {value.length ? (
        <Sortable
          label={label}
          items={value}
          keyOf={(v) => v.key}
          nameOf={(v, n) => v.label[lang] || v.label[main] || o.value(n + 1)}
          onChange={(items) => update(() => items, name)}
          row={row}
          className={css.list}
          itemClass={css.item}
          disabled={disabled}
        />
      ) : (
        <p className="soft">{o.noValues}</p>
      )}
      {!disabled && (
        <div className={css.add}>
          <TextField
            label={o.addValue}
            hint={o.addSeveral}
            autoComplete="off"
            value={text}
            onChange={setText}
            onEnter={() => add()}
          />
          <Button icon={Plus} idle={!text.trim()} onClick={add}>
            {o.addValue}
          </Button>
        </div>
      )}
      {picturing !== null && (
        <MediaPicker
          onClose={() => setPicturing(null)}
          onPick={([id]) => {
            edit(picturing, { media_id: id ?? null });
            setPicturing(null);
          }}
        />
      )}
    </div>
  );
}
/** Enter in a line of a list should not save the whole form. */
const noSubmit = (e: KeyboardEvent) => {
  if (e.key === "Enter") e.preventDefault();
};
