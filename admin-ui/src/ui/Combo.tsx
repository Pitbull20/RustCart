import { ChevronDown, Plus, X } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useDeferredValue, useId, useMemo, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { IconButton } from "./Button";
import css from "./Combo.module.css";
import { Field } from "./Field";
import { useReadOnly } from "./readOnly";

export interface Choice {
  id: string;
  name: string;
  /** What else it is found by and what helps to tell it from another one with the same name. */
  hint?: string;
  icon?: ReactNode;
}
interface Props {
  label: string;
  hideLabel?: boolean;
  hint?: ReactNode;
  error?: string;
  optional?: boolean;
  wide?: boolean;
  placeholder?: string;
  choices: Choice[];
  /** `null` when nothing is chosen, and always `null` if every choice is added to a list outside. */
  value: string | null;
  onChange: (id: string | null) => void;
  /** Makes a new one out of what has been typed. */
  create?: { label: (text: string) => string; run: (text: string) => Promise<unknown> };
  clearable?: boolean;
  disabled?: boolean;
}
/** More than anybody reads. Typing is quicker than scrolling. */
const SHOWN = 50;
const plain = (s: string) => s.trim().toLocaleLowerCase();
function search(choices: Choice[], text: string): Choice[] {
  const words = plain(text).split(/\s+/).filter(Boolean);
  return choices.filter((c) => words.every((w) => plain(`${c.name} ${c.hint ?? ""}`).includes(w)));
}

/** Choosing one of many by typing a part of its name. */
export function Combo({ choices, value, onChange, create, clearable, placeholder, ...rest }: Props) {
  const { t, f } = useI18n();
  const readOnly = useReadOnly();
  const { disabled = readOnly, ...field } = rest;
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  /** `null`: nobody is choosing now, the field shows what is chosen. */
  const [text, setText] = useState<string | null>(null);
  const [active, setActive] = useState(0);
  const [busy, setBusy] = useState(false);
  const open = text !== null;
  const chosen = choices.find((c) => c.id === value);
  const wanted = useDeferredValue(text ?? "");
  const found = useMemo(() => search(choices, wanted), [choices, wanted]);
  const shown = found.slice(0, SHOWN);
  const fresh =
    create && plain(text ?? "") && !choices.some((c) => plain(c.name) === plain(text ?? "")) ? (text ?? "").trim() : "";
  const count = shown.length + (fresh ? 1 : 0);

  const close = () => {
    setText(null);
    setActive(0);
  };
  const pick = async (n: number, from = shown) => {
    const one = from[n];
    if (one) {
      onChange(one.id);
      return close();
    }
    if (!create || !fresh || busy) return;
    setBusy(true);
    try {
      await create.run(fresh);
      close();
    } finally {
      setBusy(false);
    }
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      if (!open) return setText("");
      const next = count ? (active + step + count) % count : 0;
      setActive(next);
      document.getElementById(`${id}-${next}`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
      // Never sends the form by accident: here Enter means "this one".
      e.preventDefault();
      // Whoever types fast presses it before the list has caught up, and would get what was on the list before.
      if (open) void pick(Math.min(active, count - 1), wanted === text ? shown : search(choices, text).slice(0, SHOWN));
    } else if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation();
      close();
    }
  };
  return (
    <Field {...field}>
      {(w) => (
        <div className={css.combo}>
          <input
            {...w}
            ref={input}
            className={css.input}
            role="combobox"
            aria-expanded={open}
            aria-controls={open ? `${id}-list` : undefined}
            aria-activedescendant={open && count ? `${id}-${Math.min(active, count - 1)}` : undefined}
            aria-autocomplete="list"
            autoComplete="off"
            spellCheck={false}
            disabled={disabled}
            readOnly={busy}
            placeholder={placeholder}
            value={text ?? chosen?.name ?? ""}
            onChange={(e) => {
              setText(e.target.value);
              setActive(0);
            }}
            onMouseDown={() => !open && setText("")}
            onBlur={() => !busy && close()}
            onKeyDown={onKeyDown}
          />
          {clearable && chosen && !disabled ? (
            <IconButton label={t.controls.clear} icon={X} onClick={() => onChange(null)} />
          ) : (
            <ChevronDown className={css.arrow} size={16} aria-hidden="true" />
          )}
          {open && (
            // The focus stays in the field, so a click here must not take it away.
            // biome-ignore lint/a11y/noStaticElementInteractions: only keeps the focus
            <div className={css.popup} onMouseDown={(e) => e.preventDefault()}>
              <div id={`${id}-list`} role="listbox" aria-label={field.label}>
                {shown.map((c, n) => (
                  // biome-ignore lint/a11y/useKeyWithClickEvents: the keyboard is handled by the field
                  <div
                    key={c.id}
                    id={`${id}-${n}`}
                    role="option"
                    tabIndex={-1}
                    aria-selected={n === active}
                    data-chosen={c.id === value || undefined}
                    onClick={() => void pick(n)}
                    onPointerMove={() => setActive(n)}
                  >
                    {c.icon}
                    <span>
                      {c.name} {c.hint && <span className="small soft">{c.hint}</span>}
                    </span>
                  </div>
                ))}
                {fresh && create && (
                  // biome-ignore lint/a11y/useKeyWithClickEvents: the keyboard is handled by the field
                  <div
                    id={`${id}-${shown.length}`}
                    role="option"
                    tabIndex={-1}
                    aria-selected={active >= shown.length}
                    onClick={() => void pick(shown.length)}
                    onPointerMove={() => setActive(shown.length)}
                  >
                    <Plus size={16} aria-hidden="true" />
                    <span>{create.label(fresh)}</span>
                  </div>
                )}
              </div>
              {(count === 0 || found.length > SHOWN) && (
                <p className={css.note}>
                  {count === 0 ? t.controls.nothingFound : t.controls.more(f.number(found.length - SHOWN))}
                </p>
              )}
            </div>
          )}
        </div>
      )}
    </Field>
  );
}

interface ChipsProps {
  label: string;
  items: Choice[];
  onRemove?: (id: string) => void;
  /** Those that cannot be removed. */
  fixed?: (id: string) => boolean;
  /** Something about one of them, right after its name. */
  children?: (item: Choice, index: number) => ReactNode;
}
/** What has been chosen, when there may be several. */
export function Chips({ label, items, onRemove, fixed, children }: ChipsProps) {
  const { t } = useI18n();
  if (!items.length) return null;
  return (
    <ul className={css.chips} aria-label={label}>
      {items.map((c, n) => (
        <li key={c.id}>
          {c.icon}
          <span title={c.hint}>{c.name}</span>
          {children?.(c, n)}
          {onRemove && !fixed?.(c.id) && <IconButton label={t.controls.remove(c.name)} icon={X} onClick={() => onRemove(c.id)} />}
        </li>
      ))}
    </ul>
  );
}
