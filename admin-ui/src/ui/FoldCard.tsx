import { ChevronRight } from "lucide-react";
import { type ReactNode, useId, useState } from "react";
import css from "./FoldCard.module.css";
import page from "./Page.module.css";

interface Props {
  title: string;
  /** What is inside, in a few words, while it cannot be seen. */
  summary: string;
  /** Whether to begin with everything shown. */
  start: boolean;
  /** Something is wrong inside, so it has to be seen. */
  wrong: boolean;
  children: ReactNode;
}
/** A card for what is seldom needed. The fields are always there, only hidden: the form knows about their mistakes. */
export function FoldCard({ title, summary, start, wrong, children }: Props) {
  const id = useId();
  const [open, setOpen] = useState(start);
  // Stays open after the mistake has been corrected: a field must not disappear under one's hands.
  if (wrong && !open) setOpen(true);
  return (
    <section className={page.card}>
      <div className={css.head}>
        <h2>
          <button
            type="button"
            aria-expanded={open}
            aria-controls={`${id}-body`}
            aria-describedby={open ? undefined : `${id}-summary`}
            onClick={() => setOpen(!open)}
          >
            <ChevronRight size={18} aria-hidden="true" />
            {title}
          </button>
        </h2>
        {!open && <p id={`${id}-summary`}>{summary}</p>}
      </div>
      <div id={`${id}-body`} className={css.body} hidden={!open}>
        {children}
      </div>
    </section>
  );
}
