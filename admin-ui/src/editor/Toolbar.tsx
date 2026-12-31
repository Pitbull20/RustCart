import {
  Bold,
  Image,
  ImagePlay,
  Italic,
  Link,
  List,
  ListOrdered,
  type LucideIcon,
  Quote,
  Redo2,
  RemoveFormatting,
  Strikethrough,
  Table,
  Undo2,
} from "lucide-react";
import { toggleMark } from "prosemirror-commands";
import { redo, undo } from "prosemirror-history";
import type { Command, EditorState } from "prosemirror-state";
import {
  addColumnAfter,
  addRowAfter,
  deleteColumn,
  deleteRow,
  deleteTable,
  isInTable,
  toggleHeaderRow,
} from "prosemirror-tables";
import { type KeyboardEvent, useState } from "react";
import { useCan } from "../app/access";
import { useI18n } from "../i18n";
import { MediaPicker } from "../pages/files/MediaPicker";
import * as c from "./commands";
import css from "./Editor.module.css";
import { AltDialog, LinkDialog } from "./InsertDialogs";
import { mark, node } from "./plugins";

interface Tool {
  label: string;
  icon: LucideIcon;
  run: () => void;
  on?: boolean;
  off?: boolean;
}
interface Props {
  state: EditorState;
  run: (command: Command) => void;
}

export function Toolbar({ state, run }: Props) {
  const { t } = useI18n();
  const e = t.controls.editor;
  const canPick = useCan()("media.read");
  const [dialog, setDialog] = useState<"link" | "image" | "alt" | null>(null);
  const tool = (label: string, icon: LucideIcon, command: Command, on?: boolean): Tool => ({
    label,
    icon,
    on,
    off: !command(state),
    run: () => run(command),
  });
  const image = c.chosenImage(state);
  const groups: Tool[][] = [
    [
      tool(e.bold, Bold, toggleMark(mark("strong")), c.hasMark(state, mark("strong"))),
      tool(e.italic, Italic, toggleMark(mark("em")), c.hasMark(state, mark("em"))),
      tool(e.strike, Strikethrough, toggleMark(mark("strike")), c.hasMark(state, mark("strike"))),
      tool(e.clean, RemoveFormatting, c.clean),
    ],
    [
      tool(e.bullets, List, c.toggleList(node("bullet_list")), c.isIn(state, node("bullet_list"))),
      tool(e.numbers, ListOrdered, c.toggleList(node("ordered_list")), c.isIn(state, node("ordered_list"))),
      tool(e.quote, Quote, c.toggleQuote, c.isIn(state, node("blockquote"))),
    ],
    [
      { label: e.link, icon: Link, on: c.linkAt(state) !== null, run: () => setDialog("link") },
      ...(canPick ? [{ label: e.image, icon: Image, run: () => setDialog("image") }] : []),
      ...(image ? [{ label: e.imageEdit, icon: ImagePlay, run: () => setDialog("alt") }] : []),
      ...(isInTable(state) ? [] : [tool(e.table, Table, c.insertTable)]),
    ],
    [tool(e.undo, Undo2, undo), tool(e.redo, Redo2, redo)],
  ];
  const close = () => setDialog(null);
  return (
    <>
      <div className={css.toolbar} role="toolbar" aria-label={e.toolbar} onKeyDown={onArrows}>
        <select
          aria-label={e.style}
          value={c.styleOf(state)}
          onChange={(x) => run(c.setStyle(x.target.value as c.Style))}
          tabIndex={0}
        >
          {(["p", "h2", "h3", "h4"] as const).map((s) => (
            <option key={s} value={s}>
              {e.styles[s]}
            </option>
          ))}
        </select>
        {groups.map((tools) => (
          <span key={tools[0]?.label} className={css.group}>
            {tools.map(({ label, icon: Icon, run, on, off }) => (
              <button
                key={label}
                type="button"
                tabIndex={-1}
                aria-label={label}
                title={label}
                aria-pressed={on}
                aria-disabled={off || undefined}
                // The selection in the text must stay.
                onMouseDown={(x) => x.preventDefault()}
                onClick={() => !off && run()}
              >
                <Icon size={17} aria-hidden="true" />
              </button>
            ))}
          </span>
        ))}
        {isInTable(state) && (
          <span className={css.group}>
            <TableTools run={run} />
          </span>
        )}
      </div>
      {dialog === "link" && (
        <LinkDialog
          href={c.linkAt(state)?.href ?? ""}
          onClose={close}
          onDone={(href) => {
            close();
            run(c.setLink(href));
          }}
        />
      )}
      {dialog === "alt" && (
        <AltDialog
          alt={image?.node.attrs.alt ?? ""}
          onClose={close}
          onDone={(alt) => {
            close();
            run(c.describeImage(alt));
          }}
        />
      )}
      {dialog === "image" && (
        <MediaPicker
          multiple
          onClose={close}
          onPick={(ids) => {
            close();
            run(c.insertImages(ids));
          }}
        />
      )}
    </>
  );
}

function TableTools({ run }: Pick<Props, "run">) {
  const { t } = useI18n();
  const e = t.controls.editor;
  const commands: Record<string, [string, Command]> = {
    rowAdd: [e.rowAdd, addRowAfter],
    columnAdd: [e.columnAdd, addColumnAfter],
    header: [e.header, toggleHeaderRow],
    rowDelete: [e.rowDelete, deleteRow],
    columnDelete: [e.columnDelete, deleteColumn],
    tableDelete: [e.tableDelete, deleteTable],
  };
  return (
    <select
      aria-label={e.tableTools}
      tabIndex={-1}
      value=""
      onChange={(x) => {
        const command = commands[x.target.value]?.[1];
        if (command) run(command);
      }}
    >
      <option value="">{e.tableTools}…</option>
      {Object.entries(commands).map(([k, [label]]) => (
        <option key={k} value={k}>
          {label}
        </option>
      ))}
    </select>
  );
}

/** The toolbar is one stop for Tab, and arrows go along it. */
function onArrows(e: KeyboardEvent<HTMLElement>) {
  const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
  if (!step) return;
  const all = [...e.currentTarget.querySelectorAll<HTMLElement>("button, select")];
  const next = all[(all.indexOf(e.target as HTMLElement) + step + all.length) % all.length];
  e.preventDefault();
  for (const x of all) x.tabIndex = x === next ? 0 : -1;
  next?.focus();
}
