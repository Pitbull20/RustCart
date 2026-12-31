import type { LucideIcon } from "lucide-react";
import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { Link } from "../lib/router";
import css from "./Button.module.css";

type Look = "main" | "danger" | "quiet";
interface Common {
  look?: Look;
  icon?: LucideIcon;
  children?: ReactNode;
}
const names = (look: Look | undefined, iconOnly: boolean) =>
  [css.button, look && css[look], iconOnly && css.icon].filter(Boolean).join(" ");

type ButtonProps = Common & {
  busy?: boolean;
  /** Nothing to do yet. Unlike `disabled` it keeps the keyboard focus. */
  idle?: boolean;
  ref?: Ref<HTMLButtonElement>;
} & Omit<ButtonHTMLAttributes<HTMLButtonElement>, "className">;

export function Button({ look, icon: Icon, busy, idle, children, onClick, type = "button", ...rest }: ButtonProps) {
  return (
    <button
      {...rest}
      type={type}
      className={names(look, !children)}
      // Not `disabled`: that would throw the keyboard focus away in the middle of the work.
      aria-disabled={busy || idle || undefined}
      aria-busy={busy || undefined}
      onClick={busy || idle ? (e) => e.preventDefault() : onClick}
    >
      {busy ? <span className={css.spinner} aria-hidden="true" /> : Icon && <Icon size={17} aria-hidden="true" />}
      {children}
    </button>
  );
}

/** A button with only a picture; the label is read aloud and shown on hover. */
export function IconButton({ label, ...rest }: Omit<ButtonProps, "children"> & { label: string; icon: LucideIcon }) {
  return <Button look="quiet" aria-label={label} title={label} {...rest} />;
}

/** A page outside of the admin panel, in a new tab. */
export function OutButton({ look, icon: Icon, href, children }: Common & { href: string }) {
  return (
    <a href={href} target="_blank" rel="noreferrer" className={names(look, false)}>
      {Icon && <Icon size={17} aria-hidden="true" />}
      {children}
    </a>
  );
}

export function LinkButton({ look, icon: Icon, to, children }: Common & { to: string }) {
  return (
    <Link to={to} className={names(look, false)}>
      {Icon && <Icon size={17} aria-hidden="true" />}
      {children}
    </Link>
  );
}
