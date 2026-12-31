import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { ApiError } from "../../api/http";
import { useUnsaved } from "../../lib/router";

const MAX_BYTES = 32 << 20;
export interface UploadItem {
  id: number;
  file: File;
  state: "waiting" | "uploading" | "uploaded" | "failed";
  error?: unknown;
}
let last = 0;

/** `done` is called for every file as soon as it is on the server. */
export function useUploads(done?: (id: string, file: File) => void) {
  const queries = useQueryClient();
  const [items, setItems] = useState<UploadItem[]>([]);
  const busy = items.some((x) => x.state === "waiting" || x.state === "uploading");
  useUnsaved(() => busy);

  /** One by one: files are large, and the order in the list stays the same as chosen. */
  async function add(files: File[], isPrivate = false) {
    const fresh = files.map((file): UploadItem => {
      last += 1;
      return { id: last, file, state: "waiting" };
    });
    if (!fresh.length) return;
    setItems((all) => [...(busy ? all : []), ...fresh]);
    const mark = (id: number, change: Partial<UploadItem>) =>
      setItems((all) => all.map((x) => (x.id === id ? { ...x, ...change } : x)));
    for (const { id, file } of fresh) {
      mark(id, { state: "uploading" });
      try {
        // Found out here, not after sending all of it.
        if (file.size > MAX_BYTES) throw new ApiError(0, "too_large", "");
        const made = await api.uploadMedia({ body: { file, private: String(isPrivate) } });
        mark(id, { state: "uploaded" });
        done?.(made.id, file);
        void queries.invalidateQueries({ queryKey: ["media"] });
      } catch (error) {
        mark(id, { state: "failed", error });
      }
    }
  }
  return { items, busy, add };
}
