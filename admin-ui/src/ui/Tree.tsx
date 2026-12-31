import { ChevronRight } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
import type { Row } from "../lib/tree";
import { rem, useVisible } from "../lib/visible";
import css from "./Tree.module.css";

interface Props {
  label: string;
  rows: Row[];
  onToggle: (id: string, open: boolean) => void;
  /** Enter, and also a space if there is nothing else for it. */
  onEnter?: (row: Row) => void;
  /** Answers `true` if the key has been used. */
  onKey?: (e: KeyboardEvent, row: Row) => boolean;
  /** Whether a line is chosen, if lines can be chosen here. */
  checked?: (id: string) => boolean;
  /** The line that is being moved. */
  held?: string | null;
  describedBy?: string;
  /** The line to begin with. */
  start?: string | null;
  /** `current`: Tab may go to what is inside of this line. In others it should be skipped. */
  children: (row: Row, current: boolean) => ReactNode;
}
const HEIGHT = 2.5;

/**
 * A tree of any size. For the keyboard it is one stop: arrows go along the lines and fold them, Tab goes to the buttons
 * of the current line. Lines far from the screen are not drawn.
 */
export function TreeView({ label, rows, onToggle, onEnter, onKey, checked, held, describedBy, start, children }: Props) {
  const { t } = useI18n();
  const height = rem(HEIGHT);
  const { box, from, to } = useVisible(rows.length, height);
  const [current, setCurrent] = useState(start ?? null);
  const focus = useRef(false);
  const found = rows.findIndex((r) => r.id === (held ?? current));
  const at = Math.max(0, found);

  useEffect(() => {
    if (!focus.current) return;
    focus.current = false;
    const line = box.current?.querySelector<HTMLElement>('[role="treeitem"][tabindex="0"]');
    line?.focus({ preventScroll: true });
    line?.scrollIntoView({ block: "nearest" });
  });
  const go = (n: number) => {
    const row = rows[Math.max(0, Math.min(rows.length - 1, n))];
    if (!row) return;
    focus.current = true;
    setCurrent(row.id);
  };
  const onKeyDown = (e: KeyboardEvent, row: Row, n: number) => {
    // Keys of the buttons inside belong to the buttons.
    if (e.target !== e.currentTarget || e.altKey || e.ctrlKey || e.metaKey) return;
    if (onKey?.(e, row)) {
      focus.current = true;
      e.preventDefault();
      return;
    }
    if (e.key === "ArrowDown") go(n + 1);
    else if (e.key === "ArrowUp") go(n - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(rows.length - 1);
    else if (e.key === "ArrowRight" && row.parent) row.open ? go(n + 1) : onToggle(row.id, true);
    else if (e.key === "ArrowLeft" && row.open) onToggle(row.id, false);
    else if (e.key === "ArrowLeft" && row.depth) go(rows.findLastIndex((r, i) => i < n && r.depth < row.depth));
    else if ((e.key === "Enter" || e.key === " ") && onEnter) onEnter(row);
    else return;
    e.preventDefault();
  };
  // The current line stays even when it is scrolled away, otherwise the keyboard would lose it.
  const drawn = rows.map((row, n) => ({ row, n })).filter(({ n }) => (n >= from && n < to) || n === at);
  return (
    <div
      ref={box}
      role="tree"
      aria-label={label}
      aria-describedby={describedBy}
      aria-multiselectable={checked ? true : undefined}
      className={css.tree}
      style={{ height: rows.length * height }}
    >
      {drawn.map(({ row, n }) => (
        <div
          key={row.id}
          role="treeitem"
          tabIndex={n === at ? 0 : -1}
          aria-level={row.depth + 1}
          aria-posinset={row.index + 1}
          aria-setsize={row.count}
          aria-expanded={row.parent ? row.open : undefined}
          aria-selected={checked ? checked(row.id) : undefined}
          className={css.line}
          data-held={held === row.id || undefined}
          data-current={n === at || undefined}
          style={{ top: n * height, height, "--depth": row.depth } as CSSProperties}
          onFocus={() => setCurrent(row.id)}
          onKeyDown={(e) => onKeyDown(e, row, n)}
        >
          {row.parent ? (
            <button
              type="button"
              // The arrows do the same, and one more stop on every line would only be in the way.
              tabIndex={-1}
              className={css.toggle}
              data-open={row.open || undefined}
              aria-label={row.open ? t.controls.fold : t.controls.unfold}
              onClick={() => onToggle(row.id, !row.open)}
            >
              <ChevronRight size={16} aria-hidden="true" />
            </button>
          ) : (
            <span className={css.toggle} />
          )}
          {children(row, n === at)}
        </div>
      ))}
    </div>
  );
}
