import { CircleAlert, Eye, EyeOff } from "lucide-react";
import { type HTMLAttributes, type InputHTMLAttributes, type ReactNode, useId, useState } from "react";
import { useI18n } from "../i18n";
import { IconButton } from "./Button";
import css from "./Field.module.css";
import { useReadOnly } from "./readOnly";

interface Common {
  label: string;
  hint?: ReactNode;
  error?: string;
  required?: boolean;
  /** Says "optional" next to the label. Fields are required more often than not, so the rare case is the one marked. */
  optional?: boolean;
  wide?: boolean;
  /** Only for screen readers: a line of a list whose name is already above. */
  hideLabel?: boolean;
}
interface Wiring {
  id: string;
  required?: boolean;
  "aria-describedby"?: string;
  "aria-invalid"?: true;
}

export function FieldError({ id, children }: { id?: string; children?: string }) {
  if (!children) return null;
  return (
    <p className={css.error} id={id}>
      <CircleAlert size={15} aria-hidden="true" />
      {children}
    </p>
  );
}

/** Label, hint and error around any control, wired together for screen readers. */
export function Field({
  label,
  hint,
  error,
  required,
  optional,
  wide,
  hideLabel,
  children,
}: Common & { children: (w: Wiring) => ReactNode }) {
  const id = useId();
  const { t } = useI18n();
  const about = [hint && `${id}-hint`, error && `${id}-error`].filter(Boolean).join(" ");
  return (
    <div className={`${css.field} ${wide ? css.wide : ""}`}>
      <label className={hideLabel ? "sr-only" : css.label} htmlFor={id}>
        {label}
        {optional && <span className={css.optional}>{t.common.optional}</span>}
      </label>
      {children({
        id,
        required: required || undefined,
        "aria-describedby": about || undefined,
        "aria-invalid": error ? true : undefined,
      })}
      <FieldError id={`${id}-error`}>{error}</FieldError>
      {hint && (
        <div className={css.hint} id={`${id}-hint`}>
          {hint}
        </div>
      )}
    </div>
  );
}

type TextProps = Common & {
  value: string;
  onChange: (value: string) => void;
  mono?: boolean;
  /** Enter does this instead of sending the form. */
  onEnter?: () => void;
  /** What the value goes after: it is shown but cannot be changed. */
  prefix?: string;
} & Pick<
    InputHTMLAttributes<HTMLInputElement>,
    "name" | "type" | "autoComplete" | "inputMode" | "placeholder" | "disabled" | "maxLength" | "min"
  > &
  Pick<HTMLAttributes<HTMLInputElement>, "onBlur" | "spellCheck">;

const inputClass = (mono?: boolean) => `${css.input} ${mono ? css.mono : ""}`;

export function TextField({
  label,
  hint,
  error,
  required,
  optional,
  wide,
  hideLabel,
  value,
  onChange,
  mono,
  onEnter,
  prefix,
  ...rest
}: TextProps) {
  const readOnly = useReadOnly();
  return (
    <Field {...{ label, hint, error, required, optional, wide, hideLabel }}>
      {(w) => {
        const input = (
          <input
            {...rest}
            {...w}
            disabled={rest.disabled || readOnly}
            className={inputClass(mono)}
            value={value}
            onChange={(e) => onChange(e.target.value)}
            onKeyDown={(e) => {
              if (!onEnter || e.key !== "Enter" || e.nativeEvent.isComposing) return;
              e.preventDefault();
              onEnter();
            }}
          />
        );
        return prefix ? (
          <div className={css.prefixed}>
            <span>{prefix}</span>
            {input}
          </div>
        ) : (
          input
        );
      }}
    </Field>
  );
}

export function AreaField({
  label,
  hint,
  error,
  required,
  optional,
  wide,
  hideLabel,
  value,
  onChange,
  mono,
  ...rest
}: Omit<TextProps, "type" | "min" | "onEnter">) {
  const readOnly = useReadOnly();
  return (
    <Field {...{ label, hint, error, required, optional, wide, hideLabel }}>
      {(w) => (
        <textarea
          {...(rest as object)}
          {...w}
          disabled={rest.disabled || readOnly}
          className={`${inputClass(mono)} ${css.area}`}
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      )}
    </Field>
  );
}

export function PasswordField({
  label,
  hint,
  error,
  required,
  value,
  onChange,
  ...rest
}: Omit<TextProps, "type" | "mono" | "onEnter">) {
  const { t } = useI18n();
  const [visible, setVisible] = useState(false);
  return (
    <Field {...{ label, hint, error, required }}>
      {(w) => (
        <div className={css.password}>
          <input
            {...rest}
            {...w}
            type={visible ? "text" : "password"}
            spellCheck={false}
            autoCapitalize="off"
            className={css.input}
            value={value}
            onChange={(e) => onChange(e.target.value)}
          />
          <IconButton
            label={visible ? t.common.hidePassword : t.common.showPassword}
            icon={visible ? EyeOff : Eye}
            onClick={() => setVisible(!visible)}
          />
        </div>
      )}
    </Field>
  );
}

type SelectProps = Common & {
  name?: string;
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  children: ReactNode;
};
export function SelectField({
  label,
  hint,
  error,
  required,
  optional,
  wide,
  hideLabel,
  value,
  onChange,
  children,
  ...rest
}: SelectProps) {
  const readOnly = useReadOnly();
  return (
    <Field {...{ label, hint, error, required, optional, wide, hideLabel }}>
      {(w) => (
        <select
          {...rest}
          {...w}
          disabled={rest.disabled || readOnly}
          className={`${css.input} ${css.select}`}
          value={value}
          onChange={(e) => onChange(e.target.value)}
        >
          {children}
        </select>
      )}
    </Field>
  );
}

type CheckProps = {
  label: ReactNode;
  hint?: ReactNode;
  error?: string;
  name?: string;
  value: boolean;
  onChange: (value: boolean) => void;
  disabled?: boolean;
};
export function CheckField({ label, hint, error, value, onChange, name, disabled }: CheckProps) {
  const id = useId();
  const readOnly = useReadOnly();
  const about = [hint && `${id}-hint`, error && `${id}-error`].filter(Boolean).join(" ");
  return (
    <div className={css.check}>
      <input
        type="checkbox"
        {...{ id, name }}
        disabled={disabled || readOnly}
        checked={value}
        aria-describedby={about || undefined}
        aria-invalid={error ? true : undefined}
        onChange={(e) => onChange(e.target.checked)}
      />
      <label htmlFor={id}>{label}</label>
      <FieldError id={`${id}-error`}>{error}</FieldError>
      {hint && (
        <div className={css.hint} id={`${id}-hint`}>
          {hint}
        </div>
      )}
    </div>
  );
}
