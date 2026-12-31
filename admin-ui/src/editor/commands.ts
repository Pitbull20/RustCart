import { lift, setBlockType, wrapIn } from "prosemirror-commands";
import type { MarkType, NodeType } from "prosemirror-model";
import { liftListItem, wrapInList } from "prosemirror-schema-list";
import { type Command, type EditorState, NodeSelection, TextSelection } from "prosemirror-state";
import { mark, node } from "./plugins";
import { isAddress } from "./schema";

export const hasMark = ({ selection, storedMarks, doc }: EditorState, type: MarkType) => {
  const { from, to, empty, $from } = selection;
  return empty ? !!type.isInSet(storedMarks ?? $from.marks()) : doc.rangeHasMark(from, to, type);
};
/** Whether the cursor is somewhere inside of such a block. */
export const isIn = ({ selection: { $from } }: EditorState, type: NodeType) =>
  Array.from({ length: $from.depth }, (_, n) => $from.node(n + 1)).some((n) => n.type === type);

export type Style = "p" | "h2" | "h3" | "h4";
export function styleOf({ selection: { $from } }: EditorState): Style {
  const { type, attrs } = $from.parent;
  return type === node("heading") ? (`h${attrs.level}` as Style) : "p";
}
export const setStyle = (style: Style): Command =>
  style === "p" ? setBlockType(node("paragraph")) : setBlockType(node("heading"), { level: Number(style[1]) });

/** The same button makes a list and undoes it, or turns one kind of list into the other. */
export const toggleList =
  (type: NodeType): Command =>
  (state, dispatch, view) => {
    const { $from } = state.selection;
    for (let d = $from.depth; d > 0; d -= 1) {
      const list = $from.node(d);
      if (list.type !== node("bullet_list") && list.type !== node("ordered_list")) continue;
      if (list.type === type) return liftListItem(node("list_item"))(state, dispatch, view);
      dispatch?.(state.tr.setNodeMarkup($from.before(d), type));
      return true;
    }
    return wrapInList(type)(state, dispatch, view);
  };
export const toggleQuote: Command = (state, dispatch, view) =>
  isIn(state, node("blockquote")) ? lift(state, dispatch, view) : wrapIn(node("blockquote"))(state, dispatch, view);

export const clean: Command = (state, dispatch) => {
  const { from, to, empty } = state.selection;
  if (empty) return false;
  dispatch?.(state.tr.removeMark(from, to));
  return true;
};

export const insertTable: Command = (state, dispatch) => {
  const row = (cell: string) => {
    const cells = Array.from({ length: 2 }, () => node(cell).createAndFill());
    return node("table_row").create(
      null,
      cells.filter((c) => c !== null),
    );
  };
  const table = node("table").create(null, [row("table_header"), row("table_cell"), row("table_cell")]);
  const { $from } = state.selection;
  // Tables do not go into lists and quotes, so it stands after the outermost block.
  const at = $from.depth ? $from.after(1) : state.selection.to;
  if (dispatch) {
    const tr = state.tr.insert(at, table);
    dispatch(tr.setSelection(TextSelection.near(tr.doc.resolve(at + 1))).scrollIntoView());
  }
  return true;
};

export const insertImages =
  (ids: string[]): Command =>
  (state, dispatch) => {
    const tr = state.tr;
    for (const id of ids) tr.replaceSelectionWith(node("image").create({ src: `/files/${id}` }), false);
    dispatch?.(tr.scrollIntoView());
    return true;
  };
export const chosenImage = ({ selection }: EditorState) =>
  selection instanceof NodeSelection && selection.node.type === node("image") ? selection : null;
export const describeImage =
  (alt: string): Command =>
  (state, dispatch) => {
    const image = chosenImage(state);
    if (!image) return false;
    const tr = state.tr.setNodeMarkup(image.from, null, { ...image.node.attrs, alt });
    dispatch?.(tr.setSelection(NodeSelection.create(tr.doc, image.from)));
    return true;
  };

interface FoundLink {
  href: string;
  from: number;
  to: number;
}
/** The link under the cursor or in the selection. */
export function linkAt({ selection: { $from, from, to } }: EditorState): FoundLink | null {
  const links: FoundLink[] = [];
  $from.parent.forEach((child, offset) => {
    const href: string | undefined = mark("link").isInSet(child.marks)?.attrs.href;
    if (!href) return;
    const start = $from.start() + offset;
    const last = links.at(-1);
    // One link may consist of several parts, some of them bold.
    if (last?.to === start && last.href === href) last.to = start + child.nodeSize;
    else links.push({ href, from: start, to: start + child.nodeSize });
  });
  return links.find((l) => l.from <= to && l.to >= from) ?? null;
}
/** `null` takes the link away. Without a selection the address itself becomes the text. */
export const setLink =
  (href: string | null): Command =>
  (state, dispatch) => {
    const type = mark("link");
    const { from, to, empty } = state.selection;
    const old = linkAt(state);
    const [a, b] = empty && old ? [old.from, old.to] : [from, to];
    const tr = state.tr;
    if (a === b) {
      if (!href) return false;
      tr.insert(a, state.schema.text(href.replace(/^(mailto|tel):/, ""), [type.create({ href })]));
    } else {
      tr.removeMark(a, b, type);
      if (href) tr.addMark(a, b, type.create({ href }));
    }
    dispatch?.(tr.scrollIntoView());
    return true;
  };

/** People write addresses without `https://`. `null` if it is not an address at all. */
export function addressOf(typed: string): string | null {
  const s = typed.trim();
  if (isAddress(s)) return s;
  if (/^[^\s@/]+@[^\s@/]+\.[^\s@/]+$/.test(s)) return `mailto:${s}`;
  if (/^\+?[\d\s()-]{7,}$/.test(s)) return `tel:${s.replace(/[^\d+]/g, "")}`;
  return /^[^\s:/]+\.[^\s:/]{2,}(\/\S*)?$/.test(s) ? `https://${s}` : null;
}
