import { Plus } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { Button } from "../../ui/Button";
import { Chips } from "../../ui/Combo";
import { FieldError, TextField } from "../../ui/Field";
import { FoldCard } from "../../ui/FoldCard";
import { useReadOnly } from "../../ui/readOnly";
import { ProductPicker } from "../content/TargetField";
import { Things } from "../content/Things";
import { type ProductDraft, RELATIONS } from "./draft";
import { addTags } from "./tags";

interface Props {
  form: FormOf<ProductDraft>;
  /** The product itself cannot lead to itself. A new one has no id yet. */
  id?: string;
}
/** What the product leads to: accessories, similar and dearer things. */
export function RelatedCard({ form, id }: Props) {
  const { t } = useI18n();
  const r = t.products.around;
  const [picking, setPicking] = useState<string | null>(null);
  form.zone("relations");
  const all = form.values.relations;
  const set = (kind: string, ids: string[]) => form.update("relations", (was) => ({ ...was, [kind]: ids }), `relations.${kind}`);
  const wrong = (kind: string) =>
    Object.entries(form.errors).find(([k]) => k === `relations.${kind}` || k.startsWith(`relations.${kind}.`));
  const count = RELATIONS.reduce((n, kind) => n + (all[kind]?.length ?? 0), 0);
  return (
    <FoldCard
      title={r.title}
      summary={count ? t.catalog.productCount(count) : r.nothing}
      start={false}
      wrong={RELATIONS.some((kind) => wrong(kind))}
    >
      <div className="stack">
        {RELATIONS.map((kind) => (
          <div className="stack-s" key={kind}>
            <p className="strong">{r.kinds[kind]}</p>
            <p className="small soft">{r.about[kind]}</p>
            <Things kind="product" ids={all[kind] ?? []} onChange={(ids) => set(kind, ids)} onAdd={() => setPicking(kind)} />
            <FieldError>{wrong(kind)?.[1]}</FieldError>
          </div>
        ))}
      </div>
      {picking && (
        <ProductPicker
          without={[...(all[picking] ?? []), ...(id ? [id] : [])]}
          onClose={() => setPicking(null)}
          onPick={(chosen) => {
            setPicking(null);
            set(picking, [...(all[picking] ?? []), chosen]);
          }}
        />
      )}
    </FoldCard>
  );
}

/** Words that lead to a search for something similar, in one language. */
export function TagsField({ form, lang }: { form: FormOf<ProductDraft>; lang: string }) {
  const { t } = useI18n();
  const r = t.products.around;
  const readOnly = useReadOnly();
  const [text, setText] = useState("");
  form.zone("tags");
  const tags = form.values.tags[lang] ?? [];
  const at = `tags.${lang}`;
  const set = (next: string[]) => form.update("tags", (was) => ({ ...was, [lang]: next }), at);
  const add = () => {
    if (text.trim()) set(addTags(tags, text));
    setText("");
  };
  const wrong = Object.entries(form.errors).find(([k]) => k === at || k.startsWith(`${at}.`));
  if (readOnly && !tags.length) return null;
  return (
    <div className="stack-s">
      {!readOnly && (
        <TextField
          label={r.tags}
          hint={r.tagsHint}
          optional
          wide
          autoComplete="off"
          value={text}
          error={wrong?.[1]}
          onChange={setText}
          onEnter={add}
          // What has been typed and not added would be lost without a word when the form is saved.
          onBlur={add}
        />
      )}
      <Chips
        label={r.tags}
        items={tags.map((tag) => ({ id: tag, name: tag }))}
        onRemove={readOnly ? undefined : (tag) => set(tags.filter((x) => x !== tag))}
      />
      {text.trim() && (
        <div>
          <Button icon={Plus} onClick={add}>
            {r.addTag}
          </Button>
        </div>
      )}
    </div>
  );
}
