import { useState } from "react";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { DropZone } from "../../ui/DropZone";
import { CheckField } from "../../ui/Field";
import { UploadQueue } from "./UploadQueue";
import { useUploads } from "./uploads";

export function Upload() {
  const { t } = useI18n();
  const [isPrivate, setPrivate] = useState(false);
  const { items, add } = useUploads();
  return (
    <DropZone label={t.shop.files.pick} multiple onFiles={(files) => void add(files, isPrivate)}>
      {(pick) => (
        <>
          <div className="row">
            <span>{t.shop.files.drop}</span>
            <Button look="main" onClick={pick}>
              {t.shop.files.pick}
            </Button>
          </div>
          <CheckField label={t.shop.files.private} hint={t.shop.files.privateHint} value={isPrivate} onChange={setPrivate} />
          <UploadQueue items={items} />
        </>
      )}
    </DropZone>
  );
}
