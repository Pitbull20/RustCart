import { type ReactNode, useMemo, useState } from "react";
import { useI18n } from "../../i18n";
import { rowsOf, withParents } from "../../lib/tree";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { TreeView } from "../../ui/Tree";
import css from "./CategoryPicker.module.css";
import { type Categories, useCategories } from "./categories";

interface TreeProps {
  categories: Categories;
  chosen: string[];
  multiple?: boolean;
  onChange: (chosen: string[]) => void;
}
/** The tree with marks, for a dialog of any kind. */
export function CategoryChoice({ categories, chosen, multiple, onChange }: TreeProps) {
  const { t, f } = useI18n();
  const [text, setText] = useState("");
  const [open, setOpen] = useState(() => withParents(categories.tree, chosen));
  const { tree } = categories;
  const rows = useMemo(() => {
    const only = text.trim() ? categories.find(text) : undefined;
    return rowsOf(tree, (id) => only !== undefined || open.has(id), only);
  }, [tree, categories, open, text]);
  const toggle = (id: string) => {
    if (multiple) onChange(chosen.includes(id) ? chosen.filter((x) => x !== id) : [...chosen, id]);
    else onChange([id]);
  };
  if (!tree.items.size) return <p className="soft">{t.catalog.noCategories}</p>;
  return (
    <div className="stack">
      <TextField label={t.catalog.findCategory} type="search" autoComplete="off" value={text} onChange={setText} wide />
      <div className={css.scroll}>
        <TreeView
          label={t.shell.sections.categories}
          rows={rows}
          start={chosen[0]}
          checked={(id) => chosen.includes(id)}
          onEnter={(row) => toggle(row.id)}
          onToggle={(id, on) => {
            const next = new Set(open);
            if (on) next.add(id);
            else next.delete(id);
            setOpen(next);
          }}
        >
          {({ id }) => (
            // biome-ignore lint/a11y/noStaticElementInteractions lint/a11y/useKeyWithClickEvents: the keyboard is handled by the line around
            <span className={css.name} onClick={() => toggle(id)}>
              <span className={multiple ? css.box : css.dot} data-on={chosen.includes(id) || undefined} aria-hidden="true" />
              <span className={css.text}>{categories.nameOf(id)}</span>
              {tree.items.get(id)?.status === "hidden" && <span className="small soft">{t.catalog.hidden}</span>}
              <span className="small soft nums">{f.number(tree.items.get(id)?.products ?? 0)}</span>
            </span>
          )}
        </TreeView>
      </div>
      {rows.length === 0 && <p className="soft">{t.controls.nothingFound}</p>}
    </div>
  );
}

interface Props {
  title: string;
  chosen: string[];
  multiple?: boolean;
  onDone: (chosen: string[]) => void;
  onClose: () => void;
  /** Other choices above the tree: "all", "none". */
  extra?: ReactNode;
}
export function CategoryPicker({ title, chosen, multiple, onDone, onClose, extra }: Props) {
  const { t } = useI18n();
  const { categories } = useCategories();
  const [now, setNow] = useState(chosen);
  return (
    <Dialog title={title} onClose={onClose}>
      <div className="stack">
        {extra}
        {categories && (
          <CategoryChoice
            categories={categories}
            chosen={now}
            multiple={multiple}
            onChange={(next) => (multiple ? setNow(next) : onDone(next))}
          />
        )}
      </div>
      {multiple && (
        <DialogActions>
          <Button onClick={onClose}>{t.common.cancel}</Button>
          <Button look="main" onClick={() => onDone(now)}>
            {t.common.done}
          </Button>
        </DialogActions>
      )}
    </Dialog>
  );
}
