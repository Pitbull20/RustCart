import { useInfiniteQuery } from "@tanstack/react-query";
import { FileArchive, Files, FileText, Film, Image, Lock, type LucideIcon } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { mediaQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { Badge, CopyField, Facts } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { ask, Dialog, DialogActions } from "../../ui/Dialog";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import css from "./FilesPage.module.css";
import { Upload } from "./Upload";

const icons: Record<string, LucideIcon> = { "application/pdf": FileText, "application/zip": FileArchive };
const iconOf = (m: api.MediaView) => (m.kind === "image" ? Image : m.kind === "video" ? Film : (icons[m.mime] ?? FileText));
const isPrivate = (m: api.MediaView) => m.visibility !== "public";
const addressOf = (m: api.MediaView) => `${location.origin}/files/${m.id}`;

export default function FilesPage() {
  const { t, f } = useI18n();
  const can = useCan();
  const media = useInfiniteQuery(mediaQuery);
  const [open, setOpen] = useState<api.MediaView | null>(null);
  return (
    <>
      <PageHeader title={t.shop.files.title} intro={t.shop.files.intro} />
      <div className="stack">
        {can("media.write") && <Upload />}
        <Loaded query={media}>
          {(list) =>
            list.length ? (
              <ul className={css.grid}>
                {list.map((m) => (
                  <li key={m.id}>
                    <button type="button" className={css.file} onClick={() => setOpen(m)}>
                      <Thumb media={m} />
                      <span className={css.caption}>
                        <span>{m.original_name}</span>
                        <span className="small soft">{f.bytes(m.bytes)}</span>
                        {isPrivate(m) && (
                          <span className="small soft">
                            <Lock size={12} aria-hidden="true" /> {t.shop.files.isPrivate}
                          </span>
                        )}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <Card>
                <Empty icon={Files} title={t.shop.files.empty}>
                  {t.shop.files.emptyText}
                </Empty>
              </Card>
            )
          }
        </Loaded>
        {media.hasNextPage && (
          <div className={css.more}>
            <Button busy={media.isFetchingNextPage} onClick={() => void media.fetchNextPage()}>
              {t.common.loadMore}
            </Button>
          </div>
        )}
      </div>
      {open && <Details media={open} onClose={() => setOpen(null)} />}
    </>
  );
}

function Thumb({ media: m }: { media: api.MediaView }) {
  const Icon = iconOf(m);
  return (
    <span className={css.thumb}>
      {m.kind === "image" && !isPrivate(m) ? (
        <img src={`/files/${m.id}?w=480`} alt="" loading="lazy" decoding="async" />
      ) : (
        <Icon size={36} strokeWidth={1.25} aria-hidden="true" />
      )}
    </span>
  );
}

function Details({ media: m, onClose }: { media: api.MediaView; onClose: () => void }) {
  const { t, f } = useI18n();
  const can = useCan();
  const [link, setLink] = useState("");
  const address = isPrivate(m) ? link : addressOf(m);
  const sign = useAction(
    () => api.mediaLink({ id: m.id }),
    (r) => setLink(new URL(r.url, location.origin).href),
    { inline: true },
  );
  const remove = useAction(
    async () => {
      const question = {
        title: t.shop.files.deleteTitle,
        text: t.shop.files.deleteText(m.original_name),
        action: t.common.delete,
      };
      if (!(await ask({ ...question, danger: true }))) return;
      await api.deleteMedia({ id: m.id });
      toast({ kind: "ok", text: t.shop.files.deleted });
      onClose();
    },
    undefined,
    { inline: true },
  );
  return (
    <Dialog title={m.original_name} onClose={onClose} wide>
      {m.kind === "image" && address && (
        <div className={css.preview}>
          <img src={address} alt={m.original_name} />
        </div>
      )}
      <div className="stack">
        <Facts
          rows={[
            [t.shop.files.type, m.mime],
            [t.shop.files.size, f.bytes(m.bytes)],
            [t.shop.files.added, f.dateTime(m.created_at)],
            [
              t.shop.files.visibility,
              <Badge key="v" tone={isPrivate(m) ? "warn" : "neutral"}>
                {isPrivate(m) ? t.shop.files.isPrivate : t.shop.files.isPublic}
              </Badge>,
            ],
          ]}
        />
        {address ? (
          <div className="stack-s">
            <CopyField label={t.shop.files.address} value={address} />
            {isPrivate(m) && <p className="small soft">{t.shop.files.linkHint}</p>}
          </div>
        ) : (
          <div>
            <Button busy={sign.busy} onClick={() => sign.start()}>
              {t.shop.files.getLink}
            </Button>
          </div>
        )}
      </div>
      <Problem error={sign.problem ?? remove.problem} />
      <DialogActions>
        {can("media.write") && (
          <Button look="danger" busy={remove.busy} onClick={() => remove.start()}>
            {t.common.delete}
          </Button>
        )}
        {address && <Button onClick={() => window.open(address, "_blank", "noopener")}>{t.shop.files.openFile}</Button>}
      </DialogActions>
    </Dialog>
  );
}
