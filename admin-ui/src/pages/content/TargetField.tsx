import { useQuery } from "@tanstack/react-query";
import { useDeferredValue, useState } from "react";
import { pagesQuery, productsQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Combo } from "../../ui/Combo";
import { Dialog } from "../../ui/Dialog";
import { FieldError, SelectField, TextField } from "../../ui/Field";
import { Picture } from "../../ui/Picture";
import { useCatalog } from "../catalog/Catalog";
import { CategoryPicker } from "../catalog/CategoryPicker";
import css from "./content.module.css";
import { type Target, type TargetKind, useTargetName } from "./targets";

interface Props {
  /** What may be chosen here: a banner cannot lead to "all categories". */
  kinds: TargetKind[];
  value: Target | null;
  onChange: (target: Target | null) => void;
  /** Says that leading nowhere is fine. */
  optional?: boolean;
  errors: Record<string, string>;
  /** What the server calls the field. */
  at: string;
}
const empty = (kind: TargetKind): Target => {
  if (kind === "url") return { kind, url: "" };
  if (kind === "category" || kind === "product" || kind === "page") return { kind, id: "" };
  return { kind };
};

/** Where a line of a menu or a banner leads. */
export function TargetField({ kinds, value, onChange, optional, errors, at }: Props) {
  const { t } = useI18n();
  const c = t.content;
  const error = errors[at] ?? errors[`${at}.id`];
  return (
    <div className="stack-s">
      <SelectField
        label={c.leadsTo}
        value={value?.kind ?? ""}
        onChange={(kind) => onChange(kind ? empty(kind as TargetKind) : null)}
      >
        {optional && <option value="">{c.nowhere}</option>}
        {kinds.map((k) => (
          <option key={k} value={k}>
            {c.targets[k]}
          </option>
        ))}
      </SelectField>
      {value?.kind === "url" && (
        <TextField
          label={c.url}
          hint={c.urlHint}
          autoComplete="off"
          spellCheck={false}
          wide
          value={value.url}
          onChange={(url) => onChange({ kind: "url", url })}
          error={errors[`${at}.url`]}
        />
      )}
      {value?.kind === "page" && <PageChoice value={value.id} onChange={(id) => onChange({ kind: "page", id })} />}
      {(value?.kind === "category" || value?.kind === "product") && (
        <ThingChoice key={value.kind} value={value} onChange={(id) => onChange({ kind: value.kind, id })} />
      )}
      <FieldError>{error}</FieldError>
    </div>
  );
}

function PageChoice({ value, onChange }: { value: string; onChange: (id: string) => void }) {
  const { t } = useI18n();
  const { nameOf } = useCatalog();
  const pages = useQuery(pagesQuery);
  const choices = (pages.data ?? []).map((p) => ({
    id: p.id,
    name: nameOf(p.titles),
    hint: p.status === "draft" ? t.content.pages.draft : undefined,
  }));
  return <Combo label={t.content.targets.page} choices={choices} value={value || null} onChange={(id) => id && onChange(id)} />;
}
function ThingChoice({ value, onChange }: { value: Target & { id: string }; onChange: (id: string) => void }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(!value.id);
  const name = useTargetName(value);
  const done = (id: string | undefined) => {
    setOpen(false);
    if (id) onChange(id);
  };
  return (
    <div className="row">
      {value.id && <span className={name === null ? "soft" : "strong"}>{name === null ? t.content.gone : name}</span>}
      <Button onClick={() => setOpen(true)}>{value.id ? t.content.change : t.content.choose}</Button>
      {open &&
        (value.kind === "category" ? (
          <CategoryPicker
            title={t.catalog.pickCategory}
            chosen={value.id ? [value.id] : []}
            onDone={([id]) => done(id)}
            onClose={() => done(undefined)}
          />
        ) : (
          <ProductPicker onPick={done} onClose={() => done(undefined)} />
        ))}
    </div>
  );
}

/** One of a hundred thousand products: only the server can look through them. */
export function ProductPicker({
  without = [],
  onPick,
  onClose,
}: {
  without?: string[];
  onPick: (id: string) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [text, setText] = useState("");
  const q = useDeferredValue(text.trim());
  const found = useQuery(productsQuery({ q: q || undefined, status: "active", limit: 20 }));
  const list = (found.data?.items ?? []).filter((p) => !without.includes(p.id));
  return (
    <Dialog title={t.content.pickProduct} onClose={onClose}>
      <div className="stack">
        <TextField label={t.content.findProduct} type="search" autoComplete="off" wide value={text} onChange={setText} />
        <ul className={css.found} aria-label={t.shell.sections.products}>
          {list.map((p) => (
            <li key={p.id}>
              <button type="button" onClick={() => onPick(p.id)}>
                <Picture id={p.media_id} />
                <span>{p.title}</span>
              </button>
            </li>
          ))}
        </ul>
        {found.data && !list.length && <p className="soft">{t.controls.nothingFound}</p>}
      </div>
    </Dialog>
  );
}
