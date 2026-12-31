import { GripVertical } from "lucide-react";
import {
  type KeyboardEvent,
  memo,
  type PointerEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useI18n } from "../i18n";
import { followPointer } from "../lib/drag";
import css from "./Sortable.module.css";

interface RowProps<T> {
  item: T;
  index: number;
  /** What the row is moved by, with the mouse, a finger or arrows. Nothing if the order cannot be changed. */
  handle: ReactNode;
}
interface Props<T> {
  label: string;
  items: T[];
  keyOf: (item: T) => string;
  nameOf: (item: T, index: number) => string;
  /** Rows are drawn again only when their item or this function changes, so for long lists it should be stable. */
  row: (p: RowProps<T>) => ReactNode;
  onChange: (items: T[]) => void;
  className?: string;
  itemClass?: string;
  disabled?: boolean;
}

const STEPS: Record<string, number> = { ArrowUp: -1, ArrowLeft: -1, ArrowDown: 1, ArrowRight: 1 };

/** A list whose order is chosen by the person. */
export function Sortable<T>(p: Props<T>) {
  const { t, f } = useI18n();
  const hint = useId();
  const list = useRef<HTMLUListElement>(null);
  const latest = useRef(p);
  const refocus = useRef<string | null>(null);
  const [dragged, setDragged] = useState<string | null>(null);
  const [said, setSaid] = useState("");
  const { items, keyOf } = p;
  useLayoutEffect(() => {
    latest.current = p;
    // Moving an element on the page takes the focus away from it.
    const key = refocus.current;
    refocus.current = null;
    if (key) rowOf(list.current, key)?.querySelector<HTMLElement>("[data-handle]")?.focus();
  });

  const move = useCallback((key: string, to: number) => {
    const { items, keyOf, onChange } = latest.current;
    const from = items.findIndex((x) => keyOf(x) === key);
    const item = items[from];
    if (!item || to < 0 || to >= items.length || to === from) return false;
    onChange(items.toSpliced(from, 1).toSpliced(to, 0, item));
    return true;
  }, []);

  const onKeyDown = useCallback(
    (e: KeyboardEvent, key: string, index: number) => {
      const { items } = latest.current;
      const to = e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 : index + (STEPS[e.key] ?? 0);
      if (!(e.key in STEPS) && e.key !== "Home" && e.key !== "End") return;
      e.preventDefault();
      if (!move(key, to)) return;
      refocus.current = key;
      setSaid(t.controls.position(f.number(to + 1), f.number(items.length)));
    },
    [move, t, f],
  );

  const stop = useRef<(() => void) | undefined>(undefined);
  useEffect(() => () => stop.current?.(), []);
  const onPointerDown = useCallback(
    (e: PointerEvent, key: string) => {
      if (e.button !== 0) return;
      e.preventDefault();
      const before = latest.current.items;
      setDragged(key);
      stop.current = followPointer(e, {
        scroller: list.current,
        move(x, y) {
          const to = document.elementFromPoint(x, y)?.closest<HTMLElement>("li[data-key]");
          const from = rowOf(list.current, key);
          if (!to || !from || to === from || to.parentElement !== list.current) return;
          const [a, b] = [from.getBoundingClientRect(), to.getBoundingClientRect()];
          const down = Number(to.dataset.index) > Number(from.dataset.index);
          // A higher neighbour would jump back and forth unless the pointer is where the row is going to land.
          if (down ? y >= b.bottom - a.height : y <= b.top + a.height) move(key, Number(to.dataset.index));
        },
        end(cancelled) {
          setDragged(null);
          if (cancelled) latest.current.onChange(before);
        },
      });
    },
    [move],
  );

  const movable = !p.disabled && items.length > 1;
  return (
    <>
      <ul ref={list} className={p.className} aria-label={p.label} data-dragging={dragged !== null || undefined}>
        {items.map((item, index) => {
          const key = keyOf(item);
          return (
            <Item
              key={key}
              {...{ id: key, item, index, onKeyDown, onPointerDown }}
              row={p.row as Props<unknown>["row"]}
              className={p.itemClass}
              name={movable ? p.nameOf(item, index) : null}
              dragged={dragged === key}
              hint={hint}
            />
          );
        })}
      </ul>
      {movable && (
        <p id={hint} hidden>
          {t.controls.moveHint}
        </p>
      )}
      <p className="sr-only" role="status">
        {said}
      </p>
    </>
  );
}
const rowOf = (list: HTMLElement | null, key: string) =>
  list?.querySelector<HTMLElement>(`:scope > li[data-key="${CSS.escape(key)}"]`) ?? null;

interface ItemProps {
  id: string;
  item: unknown;
  index: number;
  row: (p: RowProps<unknown>) => ReactNode;
  className?: string;
  /** `null`: cannot be moved. */
  name: string | null;
  dragged: boolean;
  hint: string;
  onKeyDown: (e: KeyboardEvent, key: string, index: number) => void;
  onPointerDown: (e: PointerEvent, key: string) => void;
}
const Item = memo(function Item({ id, item, index, row, className, name, dragged, hint, onKeyDown, onPointerDown }: ItemProps) {
  const { t } = useI18n();
  const handle = name !== null && (
    <button
      type="button"
      data-handle
      className={css.handle}
      aria-label={t.controls.move(name)}
      aria-describedby={hint}
      title={t.controls.moveHint}
      onKeyDown={(e) => onKeyDown(e, id, index)}
      onPointerDown={(e) => onPointerDown(e, id)}
    >
      <GripVertical size={16} aria-hidden="true" />
    </button>
  );
  return (
    <li className={className} data-key={id} data-index={index} data-dragged={dragged || undefined}>
      {row({ item, index, handle })}
    </li>
  );
});
