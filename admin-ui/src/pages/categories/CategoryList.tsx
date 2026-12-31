import { ChevronsDownUp, ChevronsUpDown, FolderTree, GripVertical, Plus } from "lucide-react";
import { useId, useMemo, useRef, useState } from "react";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { Link, navigate } from "../../lib/router";
import { type Row, rowsOf } from "../../lib/tree";
import { Badge } from "../../ui/Bits";
import { Button, IconButton, LinkButton } from "../../ui/Button";
import { TextField } from "../../ui/Field";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { Picture } from "../../ui/Picture";
import { TreeView } from "../../ui/Tree";
import { CatalogGate } from "../catalog/Catalog";
import { type Categories, useCategories } from "../catalog/categories";
import { ANY, addressOf } from "../products/filter";
import css from "./CategoryList.module.css";
import { useMoving } from "./useMoving";

export default function CategoryList() {
  const { t } = useI18n();
  return (
    <CatalogGate title={t.catalog.categories.title}>
      <List />
    </CatalogGate>
  );
}

function List() {
  const { t } = useI18n();
  const c = t.catalog.categories;
  const editable = useCan()("catalog.write");
  const { query, categories } = useCategories();
  const create = editable && (
    <LinkButton look="main" icon={Plus} to="/categories/new">
      {c.create}
    </LinkButton>
  );
  return (
    <>
      <PageHeader title={c.title} intro={c.intro}>
        {categories?.tree.items.size ? create : null}
      </PageHeader>
      <Card bare>
        <Loaded query={query}>
          {(list) =>
            list.length && categories ? (
              <CategoryTree categories={categories} editable={editable} />
            ) : (
              <Empty icon={FolderTree} title={c.empty}>
                <p>{c.emptyText}</p>
                {create}
              </Empty>
            )
          }
        </Loaded>
      </Card>
    </>
  );
}

/** What was unfolded stays so after a visit to one of the categories. */
let remembered = new Set<string>();

function CategoryTree({ categories, editable }: { categories: Categories; editable: boolean }) {
  const { t } = useI18n();
  const c = t.catalog.categories;
  const hint = useId();
  const box = useRef<HTMLDivElement>(null);
  const [text, setText] = useState("");
  const [open, setOpenState] = useState(remembered);
  const setOpen = (next: Set<string>) => {
    remembered = next;
    setOpenState(next);
  };
  const toggle = (id: string, on: boolean) => {
    const next = new Set(open);
    if (on) next.add(id);
    else next.delete(id);
    setOpen(next);
  };
  const searching = text.trim() !== "";
  const { tree, held, said, onKey, onPointerDown } = useMoving({
    categories,
    box,
    isOpen: (id) => open.has(id),
    reveal: (id) => !open.has(id) && toggle(id, true),
  });
  const rows = useMemo(() => {
    const only = searching ? categories.find(text) : undefined;
    return rowsOf(tree, (id) => id !== held && (only !== undefined || open.has(id)), only);
  }, [tree, held, open, searching, text, categories]);
  const movable = editable && !searching;
  return (
    <>
      <div className={css.tools}>
        <TextField
          label={c.find}
          hideLabel
          placeholder={c.find}
          type="search"
          autoComplete="off"
          value={text}
          onChange={setText}
        />
        <div className="row">
          <Button
            look="quiet"
            icon={ChevronsUpDown}
            onClick={() => setOpen(new Set([...categories.tree.children.keys()].filter((id) => id !== null)))}
          >
            {c.unfoldAll}
          </Button>
          <Button look="quiet" icon={ChevronsDownUp} onClick={() => setOpen(new Set())}>
            {c.foldAll}
          </Button>
        </div>
      </div>
      <div ref={box} data-moving={held !== null || undefined} className={css.tree}>
        <TreeView
          label={c.title}
          rows={rows}
          held={held}
          describedBy={movable ? hint : undefined}
          onToggle={toggle}
          onEnter={(row) => void navigate(`/categories/${row.id}`)}
          onKey={movable ? onKey : undefined}
        >
          {(row, current) => (
            <Line
              {...{ row, categories }}
              tab={current ? 0 : -1}
              editable={editable}
              onPointerDown={movable ? (e) => onPointerDown(e, row) : undefined}
            />
          )}
        </TreeView>
      </div>
      {rows.length === 0 && <p className={css.hint}>{t.controls.nothingFound}</p>}
      {editable && (
        <p id={hint} className={css.hint}>
          {searching ? c.moveNotWhileSearching : c.moveHint}
        </p>
      )}
      <p className="sr-only" role="status">
        {said}
      </p>
    </>
  );
}

interface LineProps {
  row: Row;
  categories: Categories;
  tab: 0 | -1;
  editable: boolean;
  onPointerDown?: (e: React.PointerEvent) => void;
}
function Line({ row, categories, tab, editable, onPointerDown }: LineProps) {
  const { t } = useI18n();
  const c = t.catalog.categories;
  const node = categories.tree.items.get(row.id);
  const name = categories.nameOf(row.id);
  if (!node) return null;
  return (
    <>
      {node.media_id && <Picture id={node.media_id} />}
      <span className={css.name} data-hidden={node.status === "hidden" || undefined}>
        <Link to={`/categories/${row.id}`} tabIndex={tab}>
          {name}
        </Link>
      </span>
      {node.status === "hidden" && <Badge tone="neutral">{t.catalog.hidden}</Badge>}
      {node.products > 0 && (
        <Link className={css.count} to={addressOf({ ...ANY, category: row.id, direct: true })} tabIndex={tab}>
          {t.catalog.productCount(node.products)}
        </Link>
      )}
      {editable && (
        <IconButton
          label={c.createInside(name)}
          icon={Plus}
          tabIndex={tab}
          onClick={() => void navigate(`/categories/new?parent=${row.id}`)}
        />
      )}
      {onPointerDown && (
        // For the keyboard there is the space on the line itself, so this is only for a pointer.
        <span className={css.handle} title={c.move(name)} onPointerDown={onPointerDown} aria-hidden="true">
          <GripVertical size={18} />
        </span>
      )}
    </>
  );
}
