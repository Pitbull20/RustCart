import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ApiError, Cancelled } from "../api/http";
import { toast } from "../ui/Toasts";

/**
 * One change made by a button. Afterwards everything on the screen is read again: at the size of an admin panel this
 * costs little, and no screen can show what is no longer true.
 *
 * With `inline` the error is left in `problem` for the caller to show. Dialogs need this: a note in the corner of the
 * page is out of reach while a dialog is open.
 */
export function useAction<A extends unknown[], R>(
  run: (...args: A) => Promise<R>,
  done?: string | ((result: R) => void),
  { inline = false } = {},
) {
  const queries = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<unknown>(null);
  const start = async (...args: A) => {
    setBusy(true);
    setProblem(null);
    try {
      const result = await run(...args);
      await queries.invalidateQueries();
      if (typeof done === "string") toast({ kind: "ok", text: done });
      else done?.(result);
    } catch (e) {
      if (e instanceof Cancelled || (e instanceof ApiError && e.code === "unauthenticated")) return;
      if (inline) setProblem(e);
      else toast({ kind: "error", error: e });
    } finally {
      setBusy(false);
    }
  };
  /** `run` is `start` for those who need to know when it is over. */
  return { busy, problem, start: (...args: A) => void start(...args), run: start };
}
