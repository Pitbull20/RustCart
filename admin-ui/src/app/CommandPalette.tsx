import { CircleUserRound, Plus } from "lucide-react";
import { type KeyboardEvent, useId, useLayoutEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import { navigate } from "../lib/router";
import { opens, useCan, useMe } from "./access";
import css from "./CommandPalette.module.css";
import { sections } from "./sections";

/** Ctrl+K: any section or action in a few keystrokes. */
export function CommandPalette({ onClose }: { onClose: () => void }) {
  const { t, f } = useI18n();
  const can = useCan();
  const me = useMe();
  const id = useId();
  const element = useRef<HTMLDialogElement>(null);
  const [text, setText] = useState("");
  const [chosen, setChosen] = useState(0);
  useLayoutEffect(() => {
    const d = element.current;
    d?.showModal();
    return () => d?.close();
  }, []);

  const everything = [
    ...sections
      .filter((s) => opens(me, s))
      .map((s) => ({ to: s.path, name: t.shell.sections[s.id], about: t.shell.about[s.id], icon: s.icon })),
    { to: "/profile", name: t.shell.profile, about: t.shell.do.password, icon: CircleUserRound },
    ...sections
      .flatMap((s) => s.actions ?? [])
      .filter((a) => can(a.needs))
      .map((a) => ({ to: a.to, name: t.shell.do[a.id], about: "", icon: Plus })),
  ];
  const words = text.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  const found = everything.filter((x) => words.every((w) => `${x.name} ${x.about}`.toLocaleLowerCase().includes(w)));

  const open = (to: string) => {
    // Closed first: a question about unsaved changes needs the place.
    onClose();
    void navigate(to);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step && found.length) {
      e.preventDefault();
      const next = (chosen + step + found.length) % found.length;
      setChosen(next);
      document.getElementById(`${id}-${next}`)?.scrollIntoView({ block: "nearest" });
    }
    const target = found[chosen];
    if (e.key === "Enter" && target && !e.nativeEvent.isComposing) {
      e.preventDefault();
      open(target.to);
    }
  };
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: Escape does the same
    <dialog
      ref={element}
      className={css.box}
      aria-label={t.shell.search}
      onCancel={onClose}
      onClick={(e) => {
        if (e.target === element.current) onClose();
      }}
    >
      <input
        className={css.input}
        role="combobox"
        aria-expanded="true"
        aria-controls={`${id}-list`}
        aria-activedescendant={found.length ? `${id}-${chosen}` : undefined}
        aria-autocomplete="list"
        aria-label={t.shell.search}
        placeholder={t.shell.searchPlaceholder}
        autoComplete="off"
        spellCheck={false}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setChosen(0);
        }}
        onKeyDown={onKeyDown}
      />
      <div className={css.list} id={`${id}-list`} role="listbox" aria-label={t.shell.results}>
        {found.map((x, i) => (
          // biome-ignore lint/a11y/useKeyWithClickEvents: the keyboard is handled by the input
          <div
            key={x.to}
            id={`${id}-${i}`}
            role="option"
            tabIndex={-1}
            aria-selected={i === chosen}
            onClick={() => open(x.to)}
            onPointerMove={() => setChosen(i)}
          >
            <x.icon size={18} aria-hidden="true" />
            <span>
              {x.name} {x.about && <span className="soft small">{x.about}</span>}
            </span>
          </div>
        ))}
      </div>
      <p className={css.hint} role="status">
        {found.length ? `${t.shell.searchHint} · ${f.number(found.length)}` : t.shell.searchEmpty}
      </p>
    </dialog>
  );
}
