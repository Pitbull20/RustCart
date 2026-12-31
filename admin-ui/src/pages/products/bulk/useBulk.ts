import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import * as api from "../../../api/client.gen";
import { useUnsaved } from "../../../lib/router";

/** The server takes up to 500, but with smaller portions the progress moves and "Stop" is heard sooner. */
const PORTION = 100;

export interface BulkRun {
  state: "running" | "done" | "stopped" | "broken";
  done: number;
  all: number;
  changed: number;
  unchanged: number;
  failed: api.BulkFailure[];
  error?: unknown;
}

/** One action for any number of products, portion after portion. */
export function useBulk() {
  const queries = useQueryClient();
  const [run, setRun] = useState<BulkRun | null>(null);
  const stopping = useRef(false);
  useUnsaved(() => run?.state === "running");

  async function start(ids: string[], action: api.BulkAction) {
    stopping.current = false;
    let now: BulkRun = { state: "running", done: 0, all: ids.length, changed: 0, unchanged: 0, failed: [] };
    const put = (change: Partial<BulkRun>) => {
      now = { ...now, ...change };
      setRun(now);
    };
    put({});
    try {
      while (now.done < ids.length && !stopping.current) {
        const portion = ids.slice(now.done, now.done + PORTION);
        const r = await api.bulkProducts({ body: { ids: portion, action } });
        put({
          done: now.done + portion.length,
          changed: now.changed + r.changed,
          unchanged: now.unchanged + r.unchanged,
          failed: [...now.failed, ...r.failed],
        });
      }
      put({ state: now.done < ids.length ? "stopped" : "done" });
    } catch (error) {
      // A mistake in the action itself is found on the first portion: nothing has happened, so back to the form.
      if (now.done === 0) setRun(null);
      else put({ state: "broken", error });
      if (now.done === 0) throw error;
    } finally {
      void queries.invalidateQueries();
    }
  }
  return {
    run,
    start,
    stop() {
      stopping.current = true;
    },
  };
}
