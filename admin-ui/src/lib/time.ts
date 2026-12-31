import { useEffect, useState } from "react";

/** The current time, updated every `ms`, for things like "5 minutes ago". */
export function useNow(ms: number): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(timer);
  }, [ms]);
  return now;
}

/** Seconds left. Starts again when the number it was given changes. */
export function useCountdown(seconds: number | undefined): number {
  const [end, setEnd] = useState(() => ({ seconds, at: Date.now() + (seconds ?? 0) * 1000 }));
  if (end.seconds !== seconds) setEnd({ seconds, at: Date.now() + (seconds ?? 0) * 1000 });
  const now = useNow(1000);
  return Math.max(0, Math.ceil((end.at - now) / 1000));
}
