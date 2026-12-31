import { CircleAlert, CircleCheck, Info, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import { ApiError } from "../api/http";
import { useI18n } from "../i18n";
import { describe } from "../lib/describe";
import { useCountdown } from "../lib/time";
import css from "./Callout.module.css";

const icons = { info: Info, good: CircleCheck, warn: TriangleAlert, bad: CircleAlert };

export function Callout({ tone, title, children }: { tone: keyof typeof icons; title?: string; children?: ReactNode }) {
  const Icon = icons[tone];
  return (
    <div className={`${css.callout} ${css[tone]}`}>
      <Icon size={19} aria-hidden="true" />
      <div>
        {title && <p className="strong">{title}</p>}
        {typeof children === "string" ? <p>{children}</p> : children}
      </div>
    </div>
  );
}

/** For developers and for asking for help: the exact words of the server and the number to look for in its log. */
export function TechnicalDetails({ children }: { children: ReactNode }) {
  const { t } = useI18n();
  return (
    <details className={css.details}>
      <summary>{t.common.technicalDetails}</summary>
      <code>{children}</code>
    </details>
  );
}

interface ProblemProps {
  error: unknown;
  messages?: Record<string, string>;
  /** What can be done about it. */
  children?: ReactNode;
}
/** An error in full, where there is a place for it. */
export function Problem({ error, messages, children }: ProblemProps) {
  const { t, f } = useI18n();
  const wait = useCountdown(error instanceof ApiError ? error.retryAfter : undefined);
  if (!error) return null;
  const api = error instanceof ApiError ? error : undefined;
  return (
    <div role="alert" data-problem tabIndex={-1}>
      <Callout tone="bad">
        <p>{(api && messages?.[api.code]) ?? describe(error, t)}</p>
        {wait > 0 && <p className="nums">{t.auth.retryIn(f.ahead(wait))}</p>}
        {children}
        {api && api.code !== "network" && (
          <TechnicalDetails>
            {api.code}: {api.detail}
            {api.requestId && `\n${t.common.requestId(api.requestId)}`}
          </TechnicalDetails>
        )}
      </Callout>
    </div>
  );
}
