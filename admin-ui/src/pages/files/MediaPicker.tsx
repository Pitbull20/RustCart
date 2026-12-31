import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";
import { mediaQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions } from "../../ui/Dialog";
import { DropZone } from "../../ui/DropZone";
import { Loaded } from "../../ui/Page";
import { PictureChoice } from "../../ui/PictureChoice";
import { UploadQueue } from "./UploadQueue";
import { useUploads } from "./uploads";

interface Props {
  multiple?: boolean;
  /** Already there, so there is no sense in offering them again. */
  without?: string[];
  onPick: (ids: string[]) => void;
  onClose: () => void;
}

/** Pictures that have been uploaded before, with a way to upload new ones on the spot. */
export function MediaPicker({ multiple, without = [], onPick, onClose }: Props) {
  const { t } = useI18n();
  const m = t.controls.media;
  const canUpload = useCan()("media.write");
  const media = useInfiniteQuery(mediaQuery);
  const [chosen, setChosen] = useState<string[]>([]);
  const toggle = (id: string) => {
    if (!multiple) return onPick([id]);
    setChosen((all) => (all.includes(id) ? all.filter((x) => x !== id) : [...all, id]));
  };
  const { items, busy, add } = useUploads((id) => (multiple ? setChosen((all) => [...all, id]) : onPick([id])));
  return (
    <Dialog title={m.title} onClose={onClose} wide>
      <div className="stack">
        {canUpload && (
          <DropZone label={m.upload} accept="image/*" multiple={multiple} compact onFiles={(files) => void add(files)}>
            {(pick) => (
              <>
                <div className="row">
                  <span>{t.shop.files.drop}</span>
                  <Button busy={busy} onClick={pick}>
                    {t.shop.files.pick}
                  </Button>
                </div>
                <UploadQueue items={items} quiet />
              </>
            )}
          </DropZone>
        )}
        <Loaded query={media}>
          {(all) => {
            const list = all.filter((x) => x.kind === "image" && x.visibility === "public" && !without.includes(x.id));
            if (!list.length && !media.hasNextPage) return <p className="soft">{m.empty}</p>;
            return (
              <PictureChoice
                label={m.library}
                pictures={list.map((x) => ({ id: x.id, name: x.original_name }))}
                chosen={multiple ? chosen : undefined}
                onPick={toggle}
              />
            );
          }}
        </Loaded>
        {media.hasNextPage && (
          <div className="row">
            <Button busy={media.isFetchingNextPage} onClick={() => void media.fetchNextPage()}>
              {t.common.loadMore}
            </Button>
          </div>
        )}
      </div>
      {multiple && (
        <DialogActions>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button look="main" idle={!chosen.length || busy} onClick={() => onPick(chosen)}>
            {chosen.length ? m.chosen(chosen.length) : m.nothingChosen}
          </Button>
        </DialogActions>
      )}
    </Dialog>
  );
}
