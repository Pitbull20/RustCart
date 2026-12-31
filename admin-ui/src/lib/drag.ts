import type { PointerEvent } from "react";

interface Drag {
  /** Something inside of what has to be scrolled when the pointer comes to its edge. */
  scroller: Element | null;
  /** Called on every frame, so also when the page moves under a pointer that stands still. */
  move: (x: number, y: number) => void;
  end: (cancelled: boolean) => void;
}
const EDGE = 60;

function scrollParent(e: Element | null): Element {
  for (let x = e?.parentElement; x; x = x.parentElement) {
    if (x.scrollHeight > x.clientHeight && /auto|scroll/.test(getComputedStyle(x).overflowY)) return x;
  }
  return document.scrollingElement ?? document.documentElement;
}

/** Dragging with a mouse, a pen or a finger. Escape gives up. Returns a way to stop it from outside. */
export function followPointer(start: PointerEvent, { scroller, move, end }: Drag): () => void {
  let [x, y] = [start.clientX, start.clientY];
  const [x0, y0] = [x, y];
  let going = false;
  const box = scrollParent(scroller);
  const onMove = (e: globalThis.PointerEvent) => {
    if (e.pointerId !== start.pointerId) return;
    [x, y] = [e.clientX, e.clientY];
    going ||= Math.hypot(x - x0, y - y0) > 4;
  };
  const tick = () => {
    if (going) {
      const page = box === document.scrollingElement;
      const { top, bottom } = page ? { top: 0, bottom: innerHeight } : box.getBoundingClientRect();
      const beyond = y < top + EDGE ? y - top - EDGE : y > bottom - EDGE ? y - bottom + EDGE : 0;
      if (beyond) box.scrollBy(0, beyond / 4);
      move(x, y);
    }
    frame = requestAnimationFrame(tick);
  };
  let frame = requestAnimationFrame(tick);
  const finish = (cancelled: boolean) => {
    cancelAnimationFrame(frame);
    stop.abort();
    end(cancelled);
  };
  const stop = new AbortController();
  const { signal } = stop;
  window.addEventListener("pointermove", onMove, { signal });
  window.addEventListener("pointerup", (e) => e.pointerId === start.pointerId && finish(false), { signal });
  window.addEventListener("pointercancel", (e) => e.pointerId === start.pointerId && finish(true), { signal });
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      finish(true);
    },
    { signal, capture: true },
  );
  return () => {
    if (!signal.aborted) finish(true);
  };
}
