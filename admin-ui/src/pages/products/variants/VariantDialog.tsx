import { useI18n } from "../../../i18n";
import { Button } from "../../../ui/Button";
import { Dialog, DialogActions } from "../../../ui/Dialog";
import { CheckField } from "../../../ui/Field";
import { PictureChoice } from "../../../ui/PictureChoice";
import { Codes, Prices, Sizes, type VariantProps } from "./VariantFields";

interface Props extends VariantProps {
  name: string;
  /** Pictures of the whole product. */
  media: string[];
  /** Kinds of codes that other variants have. */
  codes: string[];
  physical: boolean;
  editable: boolean;
  /** Why it cannot be removed, if it cannot. */
  fixed?: string;
  onRemove: () => void;
  onClose: () => void;
}

/** Everything about one variant. Edits go right into the form of the product and are saved together with it. */
export function VariantDialog({ name, media, codes, physical, editable, fixed, onRemove, onClose, ...props }: Props) {
  const { t } = useI18n();
  const c = t.products.variantsCard;
  const { variant, edit } = props;
  const toggle = (id: string) => {
    const next = variant.media.includes(id) ? variant.media.filter((x) => x !== id) : [...variant.media, id];
    // In the order of the product, as the server keeps them.
    edit({ media: media.filter((x) => next.includes(x)) }, "media");
  };
  return (
    <Dialog title={name} onClose={onClose} wide>
      <fieldset disabled={!editable} className="stack">
        <Prices {...props} />
        <Codes {...props} others={codes} />
        <div className="stack-s">
          <h3>{c.pickPictures}</h3>
          {media.length ? (
            <PictureChoice
              label={c.pickPictures}
              pictures={media.map((id, n) => ({ id, name: t.products.photos.photo(n + 1) }))}
              chosen={variant.media}
              onPick={toggle}
            />
          ) : (
            <p className="small soft">{c.noPictures}</p>
          )}
        </div>
        {physical && <Sizes {...props} />}
        <CheckField
          label={c.hide}
          hint={c.hideHint}
          value={variant.status === "hidden"}
          onChange={(on) => edit({ status: on ? "hidden" : "active" }, "status")}
        />
      </fieldset>
      <DialogActions>
        {editable && (
          <Button look="danger" idle={!!fixed} title={fixed} onClick={onRemove}>
            {c.remove}
          </Button>
        )}
        <Button look="main" onClick={onClose}>
          {t.common.done}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
