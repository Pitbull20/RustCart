import { lazy, Suspense, useId } from "react";
import { FieldError } from "../ui/Field";
import css from "./RichText.module.css";

// The editor is larger than all the rest of the page, so it comes separately and only where there is a text to edit.
const Editor = lazy(() => import("./Editor"));

interface Props {
  label: string;
  value: string;
  onChange: (html: string) => void;
  error?: string;
  hint?: string;
  disabled?: boolean;
}

/** A text with headings, lists, pictures and tables. The value is HTML. */
export function RichText({ label, value, onChange, error, hint, disabled }: Props) {
  const id = useId();
  const about = [hint && `${id}-hint`, error && `${id}-error`].filter(Boolean).join(" ");
  return (
    <div className={css.field}>
      <span id={id} className={css.label}>
        {label}
      </span>
      <Suspense fallback={<div className={css.waiting} />}>
        <Editor
          value={value}
          onChange={onChange}
          labelledBy={id}
          describedBy={about || undefined}
          wrong={error !== undefined}
          disabled={disabled}
        />
      </Suspense>
      <FieldError id={`${id}-error`}>{error}</FieldError>
      {hint && (
        <p id={`${id}-hint`} className="small soft">
          {hint}
        </p>
      )}
    </div>
  );
}
