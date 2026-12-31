import { useI18n } from "../../i18n";
import { describe } from "../../lib/describe";
import { Badge, type Tone } from "../../ui/Bits";
import css from "./UploadQueue.module.css";
import type { UploadItem } from "./uploads";

const tones: Record<UploadItem["state"], Tone> = { waiting: "neutral", uploading: "info", uploaded: "good", failed: "bad" };

/** What is happening to every chosen file. With `quiet` those that are fine are not listed: they are seen elsewhere. */
export function UploadQueue({ items, quiet }: { items: UploadItem[]; quiet?: boolean }) {
  const { t } = useI18n();
  const done = items.filter((x) => x.state === "uploaded" || x.state === "failed").length;
  const shown = quiet ? items.filter((x) => x.state !== "uploaded") : items;
  return (
    <>
      <p className="sr-only" role="status">
        {items.length > 0 && t.shop.files.progress(done, items.length)}
      </p>
      {shown.length > 0 && (
        <ul className={css.queue}>
          {shown.map((x) => (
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
    </>
  );
}
