import { Images, X } from "lucide-react";
import { type ReactNode, useCallback, useState } from "react";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useStable } from "../../lib/stable";
import { Button, IconButton } from "../../ui/Button";
import { DropZone } from "../../ui/DropZone";
import { FieldError } from "../../ui/Field";
import { Card } from "../../ui/Page";
import { Picture } from "../../ui/Picture";
import { Sortable } from "../../ui/Sortable";
import { MediaPicker } from "../files/MediaPicker";
import { UploadQueue } from "../files/UploadQueue";
import { useUploads } from "../files/uploads";
import css from "./Photos.module.css";

interface Props {
  value: string[];
  /** Gets the present list: uploads end one after another, and each adds to what is there by then. */
  update: (change: (all: string[]) => string[]) => void;
  /** The product says which of its files are videos only after it has been saved. */
  onVideo: (id: string) => void;
  /** By the place in the list. */
  errorOf: (at: number) => string | undefined;
  error?: string;
  editable: boolean;
}
export function Photos({ value, update, onVideo, errorOf, error, editable }: Props) {
  const { t } = useI18n();
  const p = t.products.photos;
  const can = useCan();
  const [picking, setPicking] = useState(false);
  const add = (ids: string[]) => update((all) => [...all, ...ids.filter((id) => !all.includes(id))]);
  const uploads = useUploads((id, file) => {
    if (file.type.startsWith("video/")) onVideo(id);
    add([id]);
  });
  const remove = useStable((id: string) => update((all) => all.filter((x) => x !== id)));
  const row = useCallback(
    ({ item: id, index, handle }: { item: string; index: number; handle: ReactNode }) => (
      <>
        <Picture id={id} wide />
        {index === 0 && <span className={css.cover}>{p.cover}</span>}
        {editable && (
          <span className={css.tools}>
            {handle}
            <IconButton label={p.remove(index + 1)} icon={X} onClick={() => remove(id)} />
          </span>
        )}
      </>
    ),
    [p, editable, remove],
  );
  const mistake = error ?? value.map((_, n) => errorOf(n)).find(Boolean);
  return (
    <Card title={p.title} about={p.about}>
      <div className="stack">
        {value.length > 0 && (
          <Sortable
            label={p.title}
            items={value}
            keyOf={(id) => id}
            nameOf={(_, n) => p.photo(n + 1)}
            row={row}
            onChange={(ids) => update(() => ids)}
            className={css.grid}
            itemClass={css.photo}
            disabled={!editable}
          />
        )}
        <FieldError>{mistake}</FieldError>
        {editable && can("media.write") && (
          <DropZone
            label={p.pick}
            accept="image/*,video/mp4,video/webm"
            multiple
            compact
            onFiles={(files) => void uploads.add(files)}
          >
            {(pick) => (
              <>
                <div className="row">
                  <span>{p.drop}</span>
                  <Button onClick={pick}>{p.pick}</Button>
                  {can("media.read") && (
                    <Button look="quiet" icon={Images} onClick={() => setPicking(true)}>
                      {t.controls.media.fromLibrary}
                    </Button>
                  )}
                </div>
                <UploadQueue items={uploads.items} quiet />
              </>
            )}
          </DropZone>
        )}
        {editable && !can("media.write") && can("media.read") && (
          <div>
            <Button icon={Images} onClick={() => setPicking(true)}>
              {t.controls.media.fromLibrary}
            </Button>
          </div>
        )}
      </div>
      {picking && (
        <MediaPicker
          multiple
          without={value}
          onClose={() => setPicking(false)}
          onPick={(ids) => {
            setPicking(false);
            add(ids);
          }}
        />
      )}
    </Card>
  );
}
