// biome-ignore-all lint/a11y/noRedundantRoles: not redundant once CSS changes `display`, see `ui/Table.tsx`
import { ImagePlus, Pencil } from "lucide-react";
import { type KeyboardEvent, memo, useMemo } from "react";
import { useI18n } from "../../../i18n";
import { named } from "../../../lib/describe";
import type { FieldErrors } from "../../../lib/form";
import { Badge } from "../../../ui/Bits";
import { IconButton } from "../../../ui/Button";
import { FieldError } from "../../../ui/Field";
import { Picture } from "../../../ui/Picture";
import { NO_PRICE, type VariantDraft } from "./draft";
import css from "./VariantTable.module.css";

export type EditVariant = (key: string, change: Partial<VariantDraft>, at: string) => void;
interface Props {
  variants: VariantDraft[];
  nameOf: (v: VariantDraft) => string;
  currency: string;
  /** All mistakes of the form. */
  errors: FieldErrors;
  /** These should be stable: there may be 500 lines, and only the edited one should be drawn again. */
  onEdit: EditVariant;
  onOpen: (key: string) => void;
  editable: boolean;
  pricing: boolean;
}

export function VariantTable({ variants, nameOf, currency, errors, onEdit, onOpen, editable, pricing }: Props) {
  const { t } = useI18n();
  const [c, s] = [t.products.variantsCard, t.products.selling];
  const byLine = useMemo(() => {
    const own = Object.entries(errors).filter(([k]) => /^variants\.\d/.test(k));
    return Map.groupBy(own, ([k]) => Number(k.split(".")[1]));
  }, [errors]);
  return (
    <table role="table" aria-label={c.title} className={css.table}>
      <thead role="rowgroup" className={css.head}>
        <tr role="row" className={css.row}>
          <th role="columnheader" scope="col">
            <span className="sr-only">{c.pictures}</span>
          </th>
          <th role="columnheader" scope="col">
            {c.variant}
          </th>
          <th role="columnheader" scope="col">
            {s.priceIn(currency)}
          </th>
          <th role="columnheader" scope="col">
            {s.oldPrice}
          </th>
          <th role="columnheader" scope="col">
            {s.sku}
          </th>
          <th role="columnheader" scope="col">
            <span className="sr-only">{t.common.actions}</span>
          </th>
        </tr>
      </thead>
      <tbody role="rowgroup">
        {variants.map((v, n) => (
          <Line key={v.key} {...{ v, n, currency, onEdit, onOpen, editable, pricing }} name={nameOf(v)} errors={byLine.get(n)} />
        ))}
      </tbody>
    </table>
  );
}

interface LineProps extends Pick<Props, "currency" | "onEdit" | "onOpen" | "editable" | "pricing"> {
  v: VariantDraft;
  n: number;
  name: string;
  errors?: [string, string][];
}
const Line = memo(function Line({ v, n, name, currency, errors = [], onEdit, onOpen, editable, pricing }: LineProps) {
  const { t } = useI18n();
  const [c, s] = [t.products.variantsCard, t.products.selling];
  const price = v.prices[currency] ?? NO_PRICE;
  const at = `variants.${n}.`;
  const seen = [`prices.${currency}.amount`, `prices.${currency}.compare_at`, "sku"];
  const own = errors.map(([k, text]) => ({ field: k.slice(at.length), text }));
  const field = (path: string, label: string, value: string, change: (text: string) => Partial<VariantDraft>, off = false) => {
    const mistake = own.find((e) => e.field === path);
    return (
      <td role="cell" data-label={label}>
        <input
          aria-label={`${label}: ${name}`}
          aria-invalid={mistake ? true : undefined}
          aria-describedby={mistake ? `${v.key}-mistakes` : undefined}
          inputMode={path === "sku" ? undefined : "decimal"}
          autoComplete="off"
          spellCheck={false}
          disabled={off}
          value={value}
          onChange={(e) => onEdit(v.key, change(e.target.value), path.replace(/\.(amount|compare_at)$/, ""))}
          onKeyDown={downTheColumn}
        />
      </td>
    );
  };
  const put = (change: Partial<typeof price>) => ({ prices: { ...v.prices, [currency]: { ...price, ...change } } });
  return (
    <tr role="row" className={css.row} data-hidden={v.status === "hidden" || undefined}>
      <td role="cell" className={css.picture}>
        <button type="button" aria-label={c.picturesOf(name)} onClick={() => onOpen(v.key)}>
          {v.media[0] ? <Picture id={v.media[0]} /> : <ImagePlus size={18} aria-hidden="true" />}
        </button>
      </td>
      <th role="rowheader" scope="row" className={css.name}>
        {name}
        {v.status === "hidden" && <Badge tone="neutral">{c.hidden}</Badge>}
      </th>
      {field(`prices.${currency}.amount`, s.price, price.amount, (amount) => put({ amount }), !pricing)}
      {field(`prices.${currency}.compare_at`, s.oldPrice, price.compare_at, (compare_at) => put({ compare_at }), !pricing)}
      {field("sku", s.sku, v.sku, (sku) => ({ sku }), !editable)}
      <td role="cell" className={css.open}>
        <IconButton label={c.detailsOf(name)} icon={Pencil} onClick={() => onOpen(v.key)} />
      </td>
      {own.length > 0 && (
        <td role="cell" id={`${v.key}-mistakes`} className={css.mistakes}>
          {own.map(({ field, text }) => (
            <FieldError key={field}>
              {seen.includes(field) ? text : `${named(t.codes.fields, field.split(".").at(-1) ?? "")}: ${text}`}
            </FieldError>
          ))}
        </td>
      )}
    </tr>
  );
});

/** Enter goes to the same field of the next line, as in a spreadsheet, and never sends the form. */
function downTheColumn(e: KeyboardEvent<HTMLInputElement>) {
  if (e.key !== "Enter") return;
  e.preventDefault();
  const row = e.currentTarget.closest('[role="row"]');
  const place = [...(row?.querySelectorAll("input") ?? [])].indexOf(e.currentTarget);
  const next = (e.shiftKey ? row?.previousElementSibling : row?.nextElementSibling)?.querySelectorAll("input")[place];
  next?.focus();
  next?.select();
}
