import { type KeyboardEvent, type PointerEvent, type RefObject, useState } from "react";
import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { followPointer } from "../../lib/drag";
import { same } from "../../lib/same";
import { childrenOf, dropAt, moved, nextTo, placeOf, type Row, rowsOf, type Step, stepOf } from "../../lib/tree";
import { rem } from "../../lib/visible";
import type { Categories } from "../catalog/categories";

type Tree = Categories["tree"];
interface Held {
  id: string;
  /** The tree as it is going to be. */
  tree: Tree;
}
const STEPS: Record<string, Step> = { ArrowUp: "up", ArrowDown: "down", ArrowRight: "in", ArrowLeft: "out" };
/** How far one level is, as in `Tree.module.css`, and how high a line is. */
const INDENT = 1.375;
const LINE = 2.5;

interface Options {
  categories: Categories;
  isOpen: (id: string) => boolean;
  /** The branch has gone into a closed one, which must be opened for it to be seen. */
  reveal: (id: string) => void;
  /** What the lines are inside of. */
  box: RefObject<HTMLElement | null>;
}

/**
 * Moving a branch with the mouse, a finger or the keyboard. While it is in the air, the tree is shown as if it were
 * already in the new place; the server hears about it once, at the end.
 */
export function useMoving({ categories, isOpen, reveal, box }: Options) {
  const { t } = useI18n();
  const c = t.catalog.categories;
  const { tree, nameOf } = categories;
  const [held, setHeld] = useState<Held | null>(null);
  const [said, setSaid] = useState("");
  const save = useAction(
    async ({ id, tree: next }: Held) => {
      try {
        await api.moveCategory({ id, body: { parent_id: placeOf(next, id).parent, before: nextTo(next, id) } });
      } catch (e) {
        setHeld(null);
        throw e;
      }
    },
    () => {
      setHeld(null);
      setSaid(c.moved);
    },
  );

  const drop = (last: Held | null) => {
    if (!last) return;
    if (!same(placeOf(last.tree, last.id), placeOf(tree, last.id))) return save.start(last);
    setHeld(null);
    setSaid(c.left);
  };
  const giveUp = () => {
    setHeld(null);
    setSaid(c.left);
  };
  const put = (id: string, next: Tree) => {
    const { parent, index } = placeOf(next, id);
    if (parent) reveal(parent);
    setHeld({ id, tree: next });
    setSaid(c.now(nameOf(id), parent && nameOf(parent), index + 1, childrenOf(next, parent).length));
  };

  /** Answers `true` if the key was about moving. */
  const onKey = (e: KeyboardEvent, row: Row): boolean => {
    if (save.busy) return true;
    if (!held) {
      if (e.key !== " ") return false;
      setHeld({ id: row.id, tree });
      setSaid(c.taken(nameOf(row.id)));
      return true;
    }
    const step = STEPS[e.key];
    if (step) {
      const to = stepOf(held.tree, held.id, step);
      if (to) put(held.id, moved(held.tree, held.id, to));
      else setSaid(c.edge);
      return true;
    }
    if (e.key === "Enter" || e.key === " ") drop(held);
    else if (e.key === "Escape") giveUp();
    else if (e.key === "Tab") {
      giveUp();
      return false;
    }
    return true;
  };

  const onPointerDown = (e: PointerEvent, row: Row) => {
    if (e.button !== 0 || save.busy) return;
    e.preventDefault();
    const { id } = row;
    const others = rowsOf(tree, (x) => x !== id && isOpen(x)).filter((r) => r.id !== id);
    let last: Held | null = null;
    followPointer(e, {
      scroller: box.current,
      move(x, y) {
        const top = box.current?.querySelector('[role="tree"]')?.getBoundingClientRect().top ?? 0;
        const gap = Math.max(0, Math.min(others.length, Math.floor((y - top) / rem(LINE))));
        const depth = row.depth + Math.round((x - e.clientX) / rem(INDENT));
        const next = moved(tree, id, dropAt(tree, id, others, gap, depth));
        if (last && same(placeOf(last.tree, id), placeOf(next, id))) return;
        last = { id, tree: next };
        setHeld(last);
      },
      end: (cancelled) => (cancelled ? giveUp() : drop(last)),
    });
  };

  return { tree: held?.tree ?? tree, held: held?.id ?? null, said, onKey, onPointerDown };
}
