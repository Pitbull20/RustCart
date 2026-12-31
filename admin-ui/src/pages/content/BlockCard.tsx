import { ChevronRight, ImagePlus, Plus, X } from "lucide-react";
import { type ReactNode, useId, useState } from "react";
import type { Block, BlockContent, ProductSource, Slide } from "../../api/client.gen";
import { RichText } from "../../editor/RichText";
import { useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { Button, IconButton } from "../../ui/Button";
import { CheckField, Field, FieldError, SelectField, TextField } from "../../ui/Field";
import { useReadOnly } from "../../ui/readOnly";
import { Sortable } from "../../ui/Sortable";
import { useCatalog } from "../catalog/Catalog";
import { CategoryPicker } from "../catalog/CategoryPicker";
import { MediaPicker } from "../files/MediaPicker";
import { PictureField } from "../files/PictureField";
import { fromLocal, toggleLocale, toLocal } from "./blocks";
import css from "./content.module.css";
import { ProductPicker, TargetField } from "./TargetField";
import { useTargetName } from "./targets";

type Labels = Record<string, string>;
interface Props {
  block: Block;
  handle: ReactNode;
  lang: string;
  /** Languages of the store. */
  locales: string[];
  errors: FieldErrors;
  /** What the server calls this block. */
  at: string;
  onChange: (block: Block) => void;
  onRemove: () => void;
}

/** One block: a line that says what it is, and everything about it when it is open. */
export function BlockCard({ block, handle, lang, locales, errors, at, onChange, onRemove }: Props) {
  const { t, f } = useI18n();
  const b = t.content.blocks;
  const id = useId();
  const { nameOf } = useCatalog();
  const readOnly = useReadOnly();
  const { content } = block;
  const wrong = Object.keys(errors).some((k) => k === at || k.startsWith(`${at}.`));
  // Something new has to be filled in, so it is open from the start.
  const [open, setOpen] = useState(() => isBlank(content));
  if (wrong && !open) setOpen(true);
  const wrongTime = !!errors[`${at}.until`];
  const name = b.names[content.kind];
  const about = "title" in content && content.title ? nameOf(content.title) : "";
  const set = (next: BlockContent) => onChange({ ...block, content: next });
  return (
    <div className={css.block}>
      <header>
        {handle}
        <button type="button" aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}>
          <ChevronRight size={16} aria-hidden="true" /> <span className="strong">{name}</span>{" "}
          <span className="small soft">{about || summary(content, t)}</span>
        </button>
        {!readOnly && <IconButton label={t.controls.remove(name)} icon={X} onClick={onRemove} />}
      </header>
      <div id={id} hidden={!open} className="stack">
        <FieldError>{errors[at]}</FieldError>
        <Content {...{ content, lang, errors }} at={`${at}.content`} raw={at} onChange={set} />
        <details open={wrongTime || undefined}>
          <summary>{b.when}</summary>
          <div className="stack">
            <DateField label={b.from} value={block.from} onChange={(from) => onChange({ ...block, from })} />
            <DateField
              label={b.until}
              value={block.until}
              onChange={(until) => onChange({ ...block, until })}
              error={errors[`${at}.until`]}
            />
            {locales.length > 1 && (
              <fieldset className="stack-s">
                <legend className="strong">{b.locales}</legend>
                {locales.map((l) => (
                  <CheckField
                    key={l}
                    label={f.language(l)}
                    value={!block.locales?.length || block.locales.includes(l)}
                    onChange={(on) => onChange({ ...block, locales: toggleLocale(block.locales ?? [], locales, l, on) })}
                  />
                ))}
              </fieldset>
            )}
          </div>
        </details>
      </div>
    </div>
  );
}
const isBlank = (c: BlockContent) =>
  (c.kind === "slides" && !c.slides.length) || (c.kind === "text" && !Object.values(c.html).some(Boolean));
function summary(c: BlockContent, t: ReturnType<typeof useI18n>["t"]): string {
  const b = t.content.blocks;
  if (c.kind === "products") return b.sources[c.source.kind];
  if (c.kind === "slides") return b.slideCount(c.slides.length);
  if (c.kind === "categories") return c.ids?.length ? b.categoryCount(c.ids.length) : b.allCategories;
  return "";
}

interface ContentProps<C> {
  content: C;
  lang: string;
  errors: FieldErrors;
  at: string;
  /** Mistakes of a block come without the word "content". */
  raw: string;
  onChange: (content: BlockContent) => void;
}
function Content(p: ContentProps<BlockContent>) {
  const { t } = useI18n();
  const { content: c, lang, errors, raw, onChange } = p;
  const readOnly = useReadOnly();
  switch (c.kind) {
    case "text":
      return (
        <RichText
          key={lang}
          label={t.content.blocks.text}
          value={c.html[lang] ?? ""}
          onChange={(v) => onChange({ ...c, html: { ...c.html, [lang]: v } })}
          error={errors[`${raw}.html.${lang}`]}
          disabled={readOnly}
        />
      );
    case "slides":
      return <Slides {...p} content={c} />;
    case "products":
      return <Products {...p} content={c} />;
    case "categories":
      return <CategoriesOf {...p} content={c} />;
  }
}

function LabelInput(p: {
  label: string;
  hint?: string;
  value?: Labels;
  lang: string;
  onChange: (v: Labels) => void;
  error?: string;
}) {
  const { main_language: main } = useCatalog();
  const { value = {}, lang } = p;
  return (
    <TextField
      label={p.label}
      hint={p.hint}
      error={p.error}
      autoComplete="off"
      wide
      placeholder={lang === main ? undefined : value[main]}
      value={value[lang] ?? ""}
      onChange={(v) => p.onChange({ ...value, [lang]: v })}
    />
  );
}
function DateField(p: { label: string; value?: string | null; onChange: (v: string | null) => void; error?: string }) {
  return (
    <TextField
      label={p.label}
      type="datetime-local"
      value={toLocal(p.value)}
      onChange={(v) => p.onChange(fromLocal(v))}
      error={p.error}
      optional
    />
  );
}

type Of<K extends BlockContent["kind"]> = Extract<BlockContent, { kind: K }>;

function Slides({ content, lang, errors, raw, onChange }: ContentProps<Of<"slides">>) {
  const { t } = useI18n();
  const b = t.content.blocks;
  const readOnly = useReadOnly();
  const [picking, setPicking] = useState(false);
  const { slides } = content;
  const set = (n: number, change: Partial<Slide>) =>
    onChange({ ...content, slides: slides.map((s, i) => (i === n ? { ...s, ...change } : s)) });
  return (
    <div className="stack">
      <FieldError>{errors[`${raw}.slides`]}</FieldError>
      {slides.length > 0 && (
        <Sortable
          label={b.names.slides}
          items={slides.map((slide, n) => ({
            slide,
            key: `${slide.media_id}-${slides.slice(0, n).filter((x) => x.media_id === slide.media_id).length}`,
          }))}
          keyOf={(x) => x.key}
          nameOf={(_, n) => b.slide(n + 1)}
          onChange={(next) => onChange({ ...content, slides: next.map((x) => x.slide) })}
          className={css.blocks}
          disabled={readOnly}
          row={({ item: { slide: s }, index: n, handle }) => (
            <div className={css.block}>
              <header>
                {handle}
                <span className={`${css.said} strong`}>{b.slide(n + 1)}</span>
                {!readOnly && (
                  <IconButton
                    label={t.controls.remove(b.slide(n + 1))}
                    icon={X}
                    onClick={() => onChange({ ...content, slides: slides.filter((_, i) => i !== n) })}
                  />
                )}
              </header>
              <div className="stack">
                <PictureField
                  label={b.picture}
                  required
                  value={s.media_id}
                  error={errors[`${raw}.slides.${n}.media_id`]}
                  onChange={(id) => id && set(n, { media_id: id })}
                  disabled={readOnly}
                />
                <PictureField
                  label={b.narrow}
                  hint={b.narrowHint}
                  value={s.narrow_media_id ?? null}
                  error={errors[`${raw}.slides.${n}.narrow_media_id`]}
                  onChange={(id) => set(n, { narrow_media_id: id })}
                  disabled={readOnly}
                />
                <LabelInput
                  label={b.slideTitle}
                  value={s.title}
                  lang={lang}
                  onChange={(title) => set(n, { title })}
                  error={errors[`${raw}.slides.${n}.title.${lang}`]}
                />
                <LabelInput
                  label={b.slideText}
                  value={s.text}
                  lang={lang}
                  onChange={(text) => set(n, { text })}
                  error={errors[`${raw}.slides.${n}.text.${lang}`]}
                />
                <LabelInput
                  label={b.alt}
                  hint={b.altHint}
                  value={s.alt}
                  lang={lang}
                  onChange={(alt) => set(n, { alt })}
                  error={errors[`${raw}.slides.${n}.alt.${lang}`]}
                />
                <TargetField
                  kinds={["category", "product", "page", "url", "home"]}
                  optional
                  value={s.link ?? null}
                  onChange={(link) => set(n, { link: link as Slide["link"] })}
                  errors={errors}
                  at={`${raw}.slides.${n}.link`}
                />
              </div>
            </div>
          )}
        />
      )}
      {!readOnly && (
        <div className="row">
          <Button icon={ImagePlus} onClick={() => setPicking(true)}>
            {b.addPictures}
          </Button>
        </div>
      )}
      {picking && (
        <MediaPicker
          multiple
          onClose={() => setPicking(false)}
          onPick={(ids) => {
            setPicking(false);
            onChange({ ...content, slides: [...slides, ...ids.map((media_id) => ({ media_id }))] });
          }}
        />
      )}
    </div>
  );
}

function Products({ content, lang, errors, raw, onChange }: ContentProps<Of<"products">>) {
  const { t } = useI18n();
  const b = t.content.blocks;
  const { source } = content;
  const [picking, setPicking] = useState(false);
  const readOnly = useReadOnly();
  const choose = (kind: string) => {
    const next: Record<string, ProductSource> = {
      newest: { kind: "newest" },
      discounted: { kind: "discounted" },
      category: { kind: "category", id: "" },
      chosen: { kind: "chosen", ids: [] },
    };
    if (next[kind]) onChange({ ...content, source: next[kind] });
  };
  return (
    <div className="stack">
      <LabelInput
        label={b.title_}
        hint={b.titleHint}
        value={content.title}
        error={errors[`${raw}.title.${lang}`]}
        lang={lang}
        onChange={(title) => onChange({ ...content, title })}
      />
      <SelectField label={b.source} value={source.kind} onChange={choose}>
        {(["newest", "discounted", "category", "chosen"] as const).map((k) => (
          <option key={k} value={k}>
            {b.sources[k]}
          </option>
        ))}
      </SelectField>
      {source.kind === "category" && (
        <Things
          kind="category"
          ids={source.id ? [source.id] : []}
          onChange={([id]) => onChange({ ...content, source: { kind: "category", id: id ?? "" } })}
          onAdd={() => setPicking(true)}
          single
        />
      )}
      {source.kind === "chosen" && (
        <Things
          kind="product"
          ids={source.ids}
          onChange={(ids) => onChange({ ...content, source: { kind: "chosen", ids } })}
          onAdd={() => setPicking(true)}
        />
      )}
      <FieldError>{errors[`${raw}.source.ids`] ?? errors[`${raw}.source.id`]}</FieldError>
      <Field label={b.limit} error={errors[`${raw}.limit`]}>
        {(w) => (
          <input
            {...w}
            type="number"
            min={1}
            max={24}
            disabled={readOnly}
            value={content.limit}
            onChange={(e) => onChange({ ...content, limit: Number(e.target.value) })}
          />
        )}
      </Field>
      {picking && source.kind === "category" && (
        <CategoryPicker
          title={t.catalog.pickCategory}
          chosen={source.id ? [source.id] : []}
          onClose={() => setPicking(false)}
          onDone={([id]) => {
            setPicking(false);
            if (id) onChange({ ...content, source: { kind: "category", id } });
          }}
        />
      )}
      {picking && source.kind === "chosen" && (
        <ProductPicker
          without={source.ids}
          onClose={() => setPicking(false)}
          onPick={(id) => {
            setPicking(false);
            onChange({ ...content, source: { kind: "chosen", ids: [...source.ids, id] } });
          }}
        />
      )}
    </div>
  );
}

function CategoriesOf({ content, lang, errors, raw, onChange }: ContentProps<Of<"categories">>) {
  const { t } = useI18n();
  const b = t.content.blocks;
  const [picking, setPicking] = useState(false);
  const ids = content.ids ?? [];
  return (
    <div className="stack">
      <LabelInput
        label={b.title_}
        hint={b.categoriesTitleHint}
        value={content.title}
        error={errors[`${raw}.title.${lang}`]}
        lang={lang}
        onChange={(title) => onChange({ ...content, title })}
      />
      {!ids.length && <p className="soft">{b.allCategories}</p>}
      <Things kind="category" ids={ids} onChange={(next) => onChange({ ...content, ids: next })} onAdd={() => setPicking(true)} />
      <FieldError>{errors[`${raw}.ids`]}</FieldError>
      {picking && (
        <CategoryPicker
          title={t.catalog.pickCategories}
          chosen={ids}
          multiple
          onClose={() => setPicking(false)}
          onDone={(next) => {
            setPicking(false);
            onChange({ ...content, ids: next });
          }}
        />
      )}
    </div>
  );
}

/** Chosen things in their order. */
function Things(p: {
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
