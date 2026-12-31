import { SlidersVertical, Trash2, X } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../../../i18n";
import { Button, IconButton } from "../../../ui/Button";
import css from "./Bulk.module.css";
import { BulkDialog } from "./BulkDialog";

interface Props {
  ids: string[];
  /** Names of those that are on the screen. */
  titles: Map<string, string>;
  /** How many match in all, if more than there are selected. */
  total?: string;
  onAll: () => void;
  busy: boolean;
  onChange: (ids: string[]) => void;
}
/** Appears when something is selected, and stays at the bottom of the screen. */
export function BulkBar({ ids, titles, total, onAll, busy, onChange }: Props) {
  const { t } = useI18n();
  const b = t.products.bulk;
  const [open, setOpen] = useState<"change" | "delete" | null>(null);
  return (
    <section className={css.bar} data-bar aria-label={b.selected(ids.length)}>
      <span className="strong" role="status">
        {b.selected(ids.length)}
      </span>
      <IconButton label={b.unselect} icon={X} onClick={() => onChange([])} />
      <span className={css.actions}>
        {total && (
          <Button look="quiet" busy={busy} onClick={onAll}>
            {b.selectAll(total)}
          </Button>
        )}
        <Button look="main" icon={SlidersVertical} onClick={() => setOpen("change")}>
          {b.change}
        </Button>
        <Button look="danger" icon={Trash2} onClick={() => setOpen("delete")}>
          {t.common.delete}
        </Button>
      </span>
      {open && (
        <BulkDialog
          {...{ ids, titles }}
          deleting={open === "delete"}
          onClose={(gone) => {
            setOpen(null);
            if (gone) onChange([]);
          }}
        />
      )}
    </section>
  );
}
