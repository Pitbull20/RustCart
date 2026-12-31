import { X } from "lucide-react";
import { type ReactNode, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useI18n } from "../i18n";
import { Button, IconButton } from "./Button";
import css from "./Dialog.module.css";

interface Props {
  title: string;
  children: ReactNode;
  onClose: () => void;
  /** `false` when closing would lose something that is shown only once. */
  closable?: boolean;
  alert?: boolean;
  wide?: boolean;
}

/** The browser's own modal dialog: it keeps the focus inside, closes on Escape and gives the focus back. */
export function Dialog({ title, children, onClose, closable = true, alert, wide }: Props) {
  const { t } = useI18n();
  const id = useId();
  const element = useRef<HTMLDialogElement>(null);
  const hiding = useRef(false);
  useLayoutEffect(() => {
    const d = element.current;
    hiding.current = false;
    d?.showModal();
    // The browser would choose the first button, and that is the one that closes.
    d?.querySelector<HTMLElement>("input:not([type=hidden], [readonly]), select, textarea")?.focus();
    return () => {
      // Before the element leaves the page, otherwise the focus is lost.
      hiding.current = true;
      d?.close();
    };
  }, []);
  // Apart from the page: a form inside a dialog must not be a part of the form from which it has been opened.
  return createPortal(
    <dialog
      ref={element}
      className={`${css.dialog} ${wide ? css.wide : ""}`}
      role={alert ? "alertdialog" : undefined}
      aria-labelledby={id}
      onCancel={(e) => {
        if (e.target !== element.current) return;
        e.preventDefault();
        if (closable) onClose();
      }}
      onClose={() => {
        // The second Escape in a row closes a dialog no matter what the page says.
        if (element.current?.open || hiding.current) return;
        if (closable) onClose();
        else element.current?.showModal();
      }}
    >
      <div className={css.head}>
        <h2 id={id}>{title}</h2>
        {closable && !alert && <IconButton label={t.common.close} icon={X} onClick={onClose} />}
      </div>
      <div className={css.body}>{children}</div>
    </dialog>,
    document.body,
  );
}
export function DialogActions({ children }: { children: ReactNode }) {
  return <div className={css.actions}>{children}</div>;
}

interface Question {
  title: string;
  text: ReactNode;
  /** The label of the button that agrees. Says what will happen, not "OK". */
  action: string;
  cancel?: string;
  danger?: boolean;
}
type Asked = Question & { answer: (yes: boolean) => void };
let show: ((q: Asked) => void) | undefined;

/** Asks before something that is hard to undo. */
export function ask(question: Question): Promise<boolean> {
  return new Promise((answer) => (show ? show({ ...question, answer }) : answer(false)));
}
export function AskHost() {
  const { t } = useI18n();
  const [q, setQ] = useState<Asked | null>(null);
  useLayoutEffect(() => {
    show = setQ;
    return () => {
      show = undefined;
    };
  }, []);
  if (!q) return null;
  const answer = (yes: boolean) => {
    setQ(null);
    q.answer(yes);
  };
  return (
    <Dialog alert title={q.title} onClose={() => answer(false)}>
      <div className="stack">{typeof q.text === "string" ? <p>{q.text}</p> : q.text}</div>
      <DialogActions>
        <Button onClick={() => answer(false)}>{q.cancel ?? t.common.cancel}</Button>
        <Button look={q.danger ? "danger" : "main"} onClick={() => answer(true)}>
          {q.action}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
