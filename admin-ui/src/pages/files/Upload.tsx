import { useQueryClient } from "@tanstack/react-query";
import { type DragEvent, useRef, useState } from "react";
import * as api from "../../api/client.gen";
import { ApiError } from "../../api/http";
import { useI18n } from "../../i18n";
import { describe } from "../../lib/describe";
import { useUnsaved } from "../../lib/router";
import { Badge, type Tone } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { CheckField } from "../../ui/Field";
import css from "./FilesPage.module.css";

const MAX_BYTES = 32 << 20;
interface Item {
  id: number;
  file: File;
  isPrivate: boolean;
  state: "waiting" | "uploading" | "uploaded" | "failed";
  error?: unknown;
}
const tones: Record<Item["state"], Tone> = { waiting: "neutral", uploading: "info", uploaded: "good", failed: "bad" };
let last = 0;

export function Upload() {
  const { t } = useI18n();
  const queries = useQueryClient();
  const input = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const [isPrivate, setPrivate] = useState(false);
  const [items, setItems] = useState<Item[]>([]);
  const busy = items.some((x) => x.state === "waiting" || x.state === "uploading");
  useUnsaved(() => busy);

  /** One by one: files are large, and the order in the list stays the same as chosen. */
  async function add(files: File[]) {
    const fresh = files.map((file): Item => {
      last += 1;
      return { id: last, file, isPrivate, state: "waiting" };
    });
    if (!fresh.length) return;
    setItems((all) => [...(busy ? all : []), ...fresh]);
    const mark = (id: number, change: Partial<Item>) =>
      setItems((all) => all.map((x) => (x.id === id ? { ...x, ...change } : x)));
    for (const { id, file } of fresh) {
      mark(id, { state: "uploading" });
      try {
        // Found out here, not after sending all of it.
        if (file.size > MAX_BYTES) throw new ApiError(0, "too_large", "");
        await api.uploadMedia({ body: { file, private: String(isPrivate) } });
        mark(id, { state: "uploaded" });
        void queries.invalidateQueries({ queryKey: ["media"] });
      } catch (error) {
        mark(id, { state: "failed", error });
      }
    }
  }
  const onDrop = (e: DragEvent) => {
    e.preventDefault();
    setOver(false);
    void add([...e.dataTransfer.files]);
  };
  const done = items.filter((x) => x.state === "uploaded" || x.state === "failed").length;
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: dragging is an extra for the mouse, the button below does the same
    <div
      className={`${css.drop} ${over ? css.over : ""}`}
      onDragOver={(e) => {
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false);
      }}
      onDrop={onDrop}
    >
      <div className="row">
        <span>{t.shop.files.drop}</span>
        <Button look="main" onClick={() => input.current?.click()}>
          {t.shop.files.pick}
        </Button>
        <input
          ref={input}
          type="file"
          multiple
          hidden
          onChange={(e) => {
            void add([...(e.target.files ?? [])]);
            e.target.value = "";
          }}
        />
      </div>
      <CheckField label={t.shop.files.private} hint={t.shop.files.privateHint} value={isPrivate} onChange={setPrivate} />
      <p className="sr-only" role="status">
        {items.length > 0 && t.shop.files.progress(done, items.length)}
      </p>
      {items.length > 0 && (
        <ul className={css.queue}>
          {items.map((x) => (
            <li key={x.id}>
              <span>{x.file.name}</span>
              <span className="row">
                {x.error !== undefined && <span className="small">{describe(x.error, t)}</span>}
                <Badge tone={tones[x.state]}>{t.shop.files[x.state]}</Badge>
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
