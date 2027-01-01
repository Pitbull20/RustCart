import { type LucideIcon, Plus, X } from "lucide-react";
import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { Button, IconButton } from "../../ui/Button";
import { FieldError } from "../../ui/Field";
import { Card, Empty } from "../../ui/Page";
import { useReadOnly } from "../../ui/readOnly";
import { Sortable } from "../../ui/Sortable";
import css from "./selling.module.css";
import { useShop } from "./shop";

interface Listed {
  id: string;
  enabled: boolean;
  label: Record<string, string>;
}
interface Props<T extends Listed> {
  /** As the server calls the list. */
  at: string;
  title: string;
  about: string;
  add: string;
  /** What is said while there is nothing. Without a picture where that is fine. */
  empty: ReactNode;
  icon?: LucideIcon;
  items: T[];
  summary: (item: T) => string;
  /** What has to be seen at a glance, next to the name. */
  mark?: (item: T) => ReactNode;
  errors: FieldErrors;
  /** May be absent: then nothing new can be made. */
  onAdd?: () => void;
  onChange: (items: T[], at?: string) => void;
  onEdit: (item: T) => void;
  onRemove: (item: T) => void;
}
/** Ways of delivery, ways to pay or charges, in the order in which customers see them. */
export function Methods<T extends Listed>(p: Props<T>) {
  const { t } = useI18n();
  const s = t.selling;
  const readOnly = useReadOnly();
  const { nameOf } = useShop();
  const { items, at } = p;
  const called = (x: T) => nameOf(x.label) || s.nameless;
  const add = !readOnly && p.onAdd && (
    <Button look={items.length || !p.icon ? undefined : "main"} icon={Plus} onClick={p.onAdd}>
      {p.add}
    </Button>
  );
  if (!items.length && p.icon) {
    return (
      <Card title={p.title} bare>
        <Empty icon={p.icon} title={p.empty as string}>
          <p>{p.about}</p>
          {add}
        </Empty>
      </Card>
    );
  }
  return (
    <Card title={p.title} about={p.about} actions={add}>
      <div className="stack-s">
        <FieldError>{p.errors[at]}</FieldError>
        {!items.length && <p className="soft">{p.empty}</p>}
        <Sortable
          label={p.title}
          items={items}
          keyOf={(x) => x.id}
          nameOf={called}
          onChange={(next) => p.onChange(next)}
          className={css.methods}
          disabled={readOnly}
          row={({ item, index, handle }) => {
            const wrong = Object.keys(p.errors).some((k) => k.startsWith(`${at}.${index}.`));
            return (
              <>
                <div className={css.method} data-wrong={wrong || undefined} data-off={!item.enabled || undefined}>
                  {handle}
                  <input
                    type="checkbox"
                    aria-label={s.on(called(item))}
                    title={s.enabled}
                    checked={item.enabled}
                    disabled={readOnly}
                    onChange={(e) => {
                      const enabled = e.target.checked;
                      p.onChange(
                        items.map((x) => (x.id === item.id ? { ...x, enabled } : x)),
                        `${at}.${index}.enabled`,
                      );
                    }}
                  />
                  <button type="button" className={css.said} onClick={() => p.onEdit(item)}>
                    <span className="strong">{called(item)}</span>
                    {!item.enabled && <span className="small soft"> ({s.off})</span>}
                    {p.mark?.(item)}
                    <span className={css.summary}>{p.summary(item)}</span>
                  </button>
                  {!readOnly && (
                    <span className={css.tools}>
                      <Button look="quiet" onClick={() => p.onEdit(item)}>
                        {s.edit}
                        <span className="sr-only">: {called(item)}</span>
                      </Button>
                      <IconButton label={`${t.common.delete}: ${called(item)}`} icon={X} onClick={() => p.onRemove(item)} />
                    </span>
                  )}
                </div>
                <FieldError>{wrong ? s.mistakeInside : undefined}</FieldError>
              </>
            );
          }}
        />
      </div>
    </Card>
  );
}
