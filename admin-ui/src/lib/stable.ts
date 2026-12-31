import { useCallback, useLayoutEffect, useRef } from "react";

/**
 * The same function for the whole life of the component, which always does what the latest one would. For long lists:
 * a function that is new every time would have every line drawn again. Only for events, not for drawing.
 */
export function useStable<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  const latest = useRef(f);
  useLayoutEffect(() => {
    latest.current = f;
  });
  return useCallback((...args: A) => latest.current(...args), []);
}
