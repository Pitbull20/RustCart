import { baseKeymap, chainCommands, exitCode, toggleMark } from "prosemirror-commands";
import { dropCursor } from "prosemirror-dropcursor";
import { gapCursor } from "prosemirror-gapcursor";
import { history, redo, undo } from "prosemirror-history";
import { inputRules, textblockTypeInputRule, wrappingInputRule } from "prosemirror-inputrules";
import { keymap } from "prosemirror-keymap";
import type { NodeType } from "prosemirror-model";
import { liftListItem, sinkListItem, splitListItem } from "prosemirror-schema-list";
import type { Command } from "prosemirror-state";
import { goToNextCell, tableEditing } from "prosemirror-tables";
import { schema } from "./schema";

export const node = (name: string) => schema.nodes[name] as NodeType;
export const mark = (name: string) => {
  const type = schema.marks[name];
  if (!type) throw new Error(`no mark ${name}`);
  return type;
};
const item = node("list_item");

const newLine: Command = (state, dispatch) => {
  dispatch?.(state.tr.replaceSelectionWith(node("hard_break").create()).scrollIntoView());
  return true;
};

export const plugins = () => [
  // The usual signs at the beginning of a line.
  inputRules({
    rules: [
      wrappingInputRule(/^\s*[-*]\s$/, node("bullet_list")),
      wrappingInputRule(
        /^(\d+)\.\s$/,
        node("ordered_list"),
        (m) => ({ start: Number(m[1]) }),
        (m, n) => n.childCount + n.attrs.start === Number(m[1]),
      ),
      wrappingInputRule(/^\s*>\s$/, node("blockquote")),
      textblockTypeInputRule(/^(#{2,4})\s$/, node("heading"), (m) => ({ level: m[1]?.length })),
    ],
  }),
  keymap({
    "Mod-z": undo,
    "Mod-y": redo,
    "Shift-Mod-z": redo,
    "Mod-b": toggleMark(mark("strong")),
    "Mod-i": toggleMark(mark("em")),
    "Shift-Enter": chainCommands(exitCode, newLine),
    Enter: splitListItem(item),
    // Outside of lists and tables Tab leaves the editor, otherwise the keyboard could never get out of it.
    Tab: chainCommands(goToNextCell(1), sinkListItem(item)),
    "Shift-Tab": chainCommands(goToNextCell(-1), liftListItem(item)),
  }),
  keymap(baseKeymap),
  dropCursor({ width: 2, class: "drop-cursor", color: false }),
  gapCursor(),
  history(),
  tableEditing(),
];
