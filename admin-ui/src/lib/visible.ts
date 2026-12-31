import { useLayoutEffect, useRef, useState } from "react";

const EXTRA = 12;

/**
 * Thousands of lines of equal height, of which only those near the screen exist. `box` goes to the element that has
 * the height of all of them.
 */
export function useVisible(count: number, height: number) {
  const box = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState({ from: 0, to: 50 });
  useLayoutEffect(() => {
    const measure = () => {
      const top = box.current?.getBoundingClientRect().top;
      if (top === undefined) return;
      const from = Math.max(0, Math.floor(-top / height) - EXTRA);
      const to = Math.min(count, Math.ceil((innerHeight - top) / height) + EXTRA);
      setRange((r) => (r.from === from && r.to === to ? r : { from, to }));
    };
    measure();
    // Capturing hears the page as well as a dialog that scrolls by itself.
    window.addEventListener("scroll", measure, { capture: true, passive: true });
    window.addEventListener("resize", measure);
    return () => {
      window.removeEventListener("scroll", measure, { capture: true });
      window.removeEventListener("resize", measure);
    };
  }, [count, height]);
  return { box, ...range };
}

/** Pixels in a given number of `rem`: a person may have made the letters larger. */
export const rem = (n: number) => n * Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
