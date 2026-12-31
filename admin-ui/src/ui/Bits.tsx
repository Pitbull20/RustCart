import { Check, Copy } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { useI18n } from "../i18n";
import { copy } from "../lib/copy";
import { useNow } from "../lib/time";
import css from "./Bits.module.css";
import { Button } from "./Button";
import { toast } from "./Toasts";

export type Tone = "neutral" | "good" | "warn" | "bad" | "info";
export function Badge({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className={`${css.badge} ${css[tone]}`}>{children}</span>;
}

/** An identifier: a code of a store, an id of a module. */
export function Tag({ children }: { children: ReactNode }) {
  return <span className={css.tag}>{children}</span>;
}

export function CopyButton({ text, label, look }: { text: string; label?: string; look?: "main" }) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  const onClick = async () => {
    if (await copy(text)) setCopied(true);
    else toast({ kind: "ok", text: t.common.copyFailed });
  };
  return (
    <>
      <Button look={look} icon={copied ? Check : Copy} onClick={() => void onClick()}>
        {copied ? t.common.copied : (label ?? t.common.copy)}
      </Button>
      <span className="sr-only" role="status">
        {copied && t.common.copied}
      </span>
    </>
  );
}

/** Something to be sent or saved elsewhere: a link, a key. */
export function CopyField({ label, value }: { label: string; value: string }) {
  return (
    <div className={css.copy}>
      <input readOnly aria-label={label} value={value} onFocus={(e) => e.target.select()} />
      <CopyButton text={value} look="main" />
    </div>
  );
}

/** Names and values. Rows without a value are left out. */
export function Facts({ rows }: { rows: [name: string, value: ReactNode][] }) {
  return (
    <dl className={css.facts}>
      {rows
        .filter(([, v]) => v != null && v !== false)
        .map(([name, value]) => (
          <div key={name}>
            <dt>{name}</dt>
            <dd>{value}</dd>
          </div>
        ))}
    </dl>
  );
}

/** "5 minutes ago", with the exact time on hover and for machines. */
export function Ago({ at }: { at: string }) {
  const { f } = useI18n();
  const now = useNow(30_000);
  return (
    <time dateTime={at} title={f.dateTime(at)}>
      {/* Our clock ticks rarely, so something that has just happened may seem to be in the future. */}
      {f.ago(at, Math.max(now, Date.parse(at)))}
    </time>
  );
}

export function NutIcon({ className }: { className?: string }) {
  return (
    <svg className={className} width="24" height="24" viewBox="0 0 32 32" aria-hidden="true">
      <path
        fill="currentColor"
        fillRule="evenodd"
        d="M16 1.5 28.6 8.7v14.6L16 30.5 3.4 23.3V8.7zM16 10a6 6 0 1 0 0 12 6 6 0 0 0 0-12z"
      />
    </svg>
  );
}
export function Wordmark() {
  return (
    <span className={css.wordmark}>
      <NutIcon />
      RustCart
    </span>
  );
}
