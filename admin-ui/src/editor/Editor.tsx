import "prosemirror-view/style/prosemirror.css";
import "prosemirror-gapcursor/style/gapcursor.css";
import "prosemirror-tables/style/tables.css";
import type { Node } from "prosemirror-model";
import { type Command, EditorState } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import css from "./Editor.module.css";
import { clipboardParser, parse, serialize } from "./html";
import { cleanPasted } from "./paste";
import { plugins } from "./plugins";
import { Toolbar } from "./Toolbar";

export interface EditorProps {
  value: string;
  onChange: (html: string) => void;
  labelledBy: string;
  describedBy?: string;
  wrong?: boolean;
  disabled?: boolean;
}
/** The browser is not allowed to load pictures of other sites here. A name is better than a broken picture. */
function imageView(node: Node) {
  const { src, alt } = node.attrs;
  if (/^https?:/i.test(src)) {
    const dom = document.createElement("span");
    dom.className = css.foreign ?? "";
    dom.textContent = src;
    return { dom };
  }
  const dom = document.createElement("img");
  dom.src = src;
  dom.alt = alt;
  return { dom };
}
const stateOf = (doc: Node) => EditorState.create({ doc, plugins: plugins() });

export default function Editor(props: EditorProps) {
  const { value, labelledBy, describedBy, wrong, disabled } = props;
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const latest = useRef(props);
  useLayoutEffect(() => {
    latest.current = props;
  });
  /** What the value looked like when it came, and the document made of it. */
  const [origin, setOrigin] = useState(() => ({ html: value, doc: parse(value) }));
  const [state, setState] = useState(() => stateOf(origin.doc));
  const now = useRef({ state, origin });
  const sent = useRef(value);

  // The value has been changed from outside: saved, or given up.
  if (value !== origin.html && value !== sent.current) {
    const doc = parse(value);
    // The server may write the same thing a bit differently. That is no reason to throw the cursor to the beginning.
    const kept = doc.eq(state.doc) ? state : stateOf(doc);
    now.current = { state: kept, origin: { html: value, doc: kept.doc } };
    sent.current = value;
    setOrigin(now.current.origin);
    setState(kept);
  }
  useLayoutEffect(() => {
    const v = view.current;
    if (v && v.state !== state) v.updateState(state);
  }, [state]);

  useEffect(() => {
    if (!host.current) return;
    const v = new EditorView(host.current, {
      state: now.current.state,
      clipboardParser,
      transformPastedHTML: cleanPasted,
      nodeViews: { image: imageView },
      editable: () => !latest.current.disabled,
      attributes: () => {
        const p = latest.current;
        return {
          role: "textbox",
          "aria-multiline": "true",
          "aria-labelledby": p.labelledBy,
          ...(p.describedBy ? { "aria-describedby": p.describedBy } : {}),
          ...(p.wrong ? { "aria-invalid": "true" } : {}),
          class: css.content ?? "",
        };
      },
      dispatchTransaction(tr) {
        const next = v.state.apply(tr);
        v.updateState(next);
        now.current.state = next;
        setState(next);
        if (!tr.docChanged) return;
        const { origin } = now.current;
        // Undoing everything gives exactly what was there, even if we would have written it differently.
        const html = next.doc.eq(origin.doc) ? origin.html : serialize(next.doc);
        if (html === sent.current) return;
        sent.current = html;
        latest.current.onChange(html);
      },
    });
    view.current = v;
    return () => {
      view.current = null;
      v.destroy();
    };
  }, []);
  // The attributes are read again only when the view is told to.
  // biome-ignore lint/correctness/useExhaustiveDependencies: these are what the attributes are made of
  useEffect(() => view.current?.setProps({}), [labelledBy, describedBy, wrong, disabled]);

  const run = (command: Command) => {
    const v = view.current;
    if (!v) return;
    command(v.state, v.dispatch, v);
    v.focus();
  };
  return (
    <div className={css.editor} data-wrong={wrong || undefined} data-disabled={disabled || undefined}>
      {!disabled && <Toolbar state={state} run={run} />}
      <div ref={host} />
    </div>
  );
}
