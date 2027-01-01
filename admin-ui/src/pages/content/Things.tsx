import { Plus, X } from "lucide-react";
import { useI18n } from "../../i18n";
import { Button, IconButton } from "../../ui/Button";
import { useReadOnly } from "../../ui/readOnly";
import { Sortable } from "../../ui/Sortable";
import css from "./content.module.css";
import { useTargetName } from "./targets";

/** Chosen things in their order. */
export function Things(p: {
  kind: "category" | "product";
  ids: string[];
  onChange: (ids: string[]) => void;
  onAdd: () => void;
  single?: boolean;
}) {
  const { t } = useI18n();
  const b = t.content.blocks;
  const readOnly = useReadOnly();
  return (
    <div className="stack-s">
      {p.ids.length > 0 && (
        <Sortable
          label={b.chosen}
          items={p.ids}
          keyOf={(id) => id}
          nameOf={(_, n) => String(n + 1)}
          onChange={p.onChange}
          className={css.lines}
          disabled={readOnly}
          row={({ item: id, handle }) => (
            <div className={css.line}>
              {handle}
              <ThingName kind={p.kind} id={id} />
              {!readOnly && (
                <IconButton label={t.common.delete} icon={X} onClick={() => p.onChange(p.ids.filter((x) => x !== id))} />
              )}
            </div>
          )}
        />
      )}
      {!readOnly && (
        <div className="row">
          <Button icon={Plus} onClick={p.onAdd}>
            {p.kind === "product" ? b.addProduct : p.single && p.ids.length ? t.content.change : b.pickCategory}
          </Button>
        </div>
      )}
    </div>
  );
}
function ThingName({ kind, id }: { kind: "category" | "product"; id: string }) {
  const { t } = useI18n();
  const name = useTargetName({ kind, id });
  return <span className={`${css.said} ${name === null ? "soft" : ""}`}>{name === null ? t.content.gone : name}</span>;
}
