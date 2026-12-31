import type { UseQueryResult } from "@tanstack/react-query";
import { ChevronLeft, Lock, type LucideIcon, RefreshCw, TriangleAlert } from "lucide-react";
import { type ReactNode, useEffect, useRef } from "react";
import { ApiError } from "../api/http";
import { useI18n } from "../i18n";
import type { Form as FormState } from "../lib/form";
import { Link } from "../lib/router";
import { Button, LinkButton } from "./Button";
import { Problem } from "./Callout";
import css from "./Page.module.css";

let first = true;

/** The title of a page. On every move to another page the focus goes here, so that a screen reader says where we are. */
export function PageHeader(p: { title: string; back?: { to: string; label: string }; intro?: ReactNode; children?: ReactNode }) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    document.title = `${p.title} · RustCart`;
  }, [p.title]);
  useEffect(() => {
    // Not on the very first page: there the browser starts reading from the top by itself.
    if (!first) heading.current?.focus({ preventScroll: true });
    first = false;
  }, []);
  return (
    <header className={css.header}>
      {p.back && (
        <Link className={css.back} to={p.back.to}>
          <ChevronLeft size={16} aria-hidden="true" />
          {p.back.label}
        </Link>
      )}
      <div className={css.title}>
        <h1 ref={heading} tabIndex={-1}>
          {p.title}
        </h1>
        {p.children && <div className="row">{p.children}</div>}
      </div>
      {p.intro && <div className={css.intro}>{p.intro}</div>}
    </header>
  );
}

export function Card(p: { title?: ReactNode; about?: ReactNode; actions?: ReactNode; bare?: boolean; children?: ReactNode }) {
  return (
    <section className={css.card}>
      {(p.title || p.actions) && (
        <div className={css.cardHead}>
          <h2>{p.title}</h2>
          {p.actions && <div className="row">{p.actions}</div>}
          {p.about && <p>{p.about}</p>}
        </div>
      )}
      {p.children && <div className={p.bare ? undefined : css.cardBody}>{p.children}</div>}
    </section>
  );
}

export function Empty({ icon: Icon, title, children }: { icon: LucideIcon; title: string; children?: ReactNode }) {
  return (
    <div className={css.empty}>
      <Icon size={32} strokeWidth={1.5} aria-hidden="true" />
      <h2>{title}</h2>
      {typeof children === "string" ? <p>{children}</p> : children}
    </div>
  );
}

export function Loading() {
  const { t } = useI18n();
  return (
    <div className={css.loading} role="status" aria-label={t.common.loading}>
      <span />
      <span />
      <span />
    </div>
  );
}

/** A whole page that only says something. */
export function Message({ title, text, children }: { title: string; text: string; children?: ReactNode }) {
  return (
    <>
      <PageHeader title={title} intro={text} />
      {children}
    </>
  );
}
export function NotFound() {
  const { t } = useI18n();
  return (
    <Message title={t.common.notFoundTitle} text={t.common.notFoundText}>
      <LinkButton to="/">{t.common.toStart}</LinkButton>
    </Message>
  );
}

function Failed({ error, retry }: { error: unknown; retry: () => void }) {
  const { t } = useI18n();
  const code = error instanceof ApiError ? error.code : "";
  if (code === "denied") {
    return (
      <Empty icon={Lock} title={t.common.noAccessTitle}>
        {t.common.noAccessText}
      </Empty>
    );
  }
  return (
    <Empty icon={TriangleAlert} title={t.common.failedToLoad}>
      <Problem error={error} />
      <Button icon={RefreshCw} onClick={retry}>
        {t.common.retry}
      </Button>
    </Empty>
  );
}

/** Shows what has been read, or that it is being read, or why it could not be. */
export function Loaded<T>({ query, children }: { query: UseQueryResult<T>; children: (data: T) => ReactNode }) {
  if (query.data !== undefined) {
    return (
      <>
        {query.isRefetchError && <Problem error={query.error} />}
        {children(query.data)}
      </>
    );
  }
  if (query.isError) return <Failed error={query.error} retry={() => void query.refetch()} />;
  return <Loading />;
}

interface FormProps {
  form: FormState;
  /** The label of the button that saves. */
  action: string;
  look?: "danger";
  /** There is something to save even without edits: an invitation, a request for a new key. */
  always?: boolean;
  extra?: ReactNode;
  children: ReactNode;
}
export function Form({ form, action, look, always, extra, children }: FormProps) {
  return (
    <form ref={form.element} onSubmit={form.onSubmit} noValidate>
      <div className="stack">
        {children}
        {form.problem != null && <Problem error={form.problem} messages={form.messages} />}
      </div>
      <div className={css.actions} data-stuck={form.dirty && !always}>
        <Button type="submit" look={look ?? "main"} busy={form.busy} idle={!always && !form.dirty}>
          {action}
        </Button>
        {extra}
      </div>
    </form>
  );
}
