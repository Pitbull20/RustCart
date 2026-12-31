import { X } from "lucide-react";
import { useId, useState } from "react";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Button, IconButton } from "../../ui/Button";
import { FieldError } from "../../ui/Field";
import { Picture } from "../../ui/Picture";
import { MediaPicker } from "./MediaPicker";
import css from "./PictureField.module.css";

interface Props {
  label: string;
  value: string | null;
  onChange: (id: string | null) => void;
  error?: string;
  hint?: string;
  /** It can be replaced, but not taken away. */
  required?: boolean;
  disabled?: boolean;
}
/** One picture of something: a logo, a cover. */
export function PictureField({ label, value, onChange, error, hint, required, disabled }: Props) {
  const { t } = useI18n();
  const id = useId();
  const [open, setOpen] = useState(false);
  const canSee = useCan()("media.read");
  return (
    <fieldset className={css.field} aria-labelledby={id}>
      <span id={id} className="strong">
        {label}
      </span>
      <div className="row">
        <span className={css.box}>
          <Picture id={value} wide />
        </span>
        {canSee && !disabled && (
          <Button onClick={() => setOpen(true)}>
            {value ? t.shop.files.replace : t.shop.files.choose}
            <span className="sr-only"> — {label}</span>
          </Button>
        )}
        {value && !required && !disabled && (
          <IconButton label={t.controls.remove(label)} icon={X} onClick={() => onChange(null)} />
        )}
      </div>
      <FieldError>{error}</FieldError>
      {hint && <p className="small soft">{hint}</p>}
      {open && (
        <MediaPicker
          onClose={() => setOpen(false)}
          onPick={([picked]) => {
            setOpen(false);
            if (picked) onChange(picked);
          }}
        />
      )}
    </fieldset>
  );
}
