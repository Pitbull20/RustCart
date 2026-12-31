import { useCan } from "../../../app/access";
import { useI18n } from "../../../i18n";
import { TextField } from "../../../ui/Field";
import { useCatalog } from "../../catalog/Catalog";
import { NO_PRICE, type PriceDraft, SIZES, type VariantDraft } from "./draft";
import css from "./VariantFields.module.css";

export interface VariantProps {
  variant: VariantDraft;
  /** `at` is the edited field as the server calls it. */
  edit: (change: Partial<VariantDraft>, at: string) => void;
  errorOf: (field: string) => string | undefined;
}

/** A price and an old price in every currency of the shop. */
export function Prices({ variant, edit, errorOf }: VariantProps) {
  const { t } = useI18n();
  const s = t.products.selling;
  const { currencies } = useCatalog();
  const allowed = useCan()("price.write");
  const put = (currency: string, change: Partial<PriceDraft>) => {
    const price = { ...NO_PRICE, ...variant.prices[currency], ...change };
    edit({ prices: { ...variant.prices, [currency]: price } }, `prices.${currency}`);
  };
  return (
    <div className="stack">
      {currencies.map(({ code }) => {
        const { amount, compare_at } = variant.prices[code] ?? NO_PRICE;
        const common = { inputMode: "decimal", autoComplete: "off", disabled: !allowed } as const;
        return (
          <div key={code} className={css.pair}>
            <TextField
              {...common}
              label={s.priceIn(code)}
              value={amount}
              onChange={(v) => put(code, { amount: v })}
              error={errorOf(`prices.${code}.amount`)}
            />
            <TextField
              {...common}
              label={s.oldPriceIn(code)}
              optional
              hint={code === currencies[0]?.code ? s.oldPriceHint : undefined}
              value={compare_at}
              onChange={(v) => put(code, { compare_at: v })}
              error={errorOf(`prices.${code}.compare_at`)}
            />
          </div>
        );
      })}
      {!allowed && <p className="small soft">{s.noRight}</p>}
    </div>
  );
}

const USUAL = ["ean", "mpn"];
/** The SKU and codes by which the thing is known to others. */
export function Codes({ variant, edit, errorOf, others = [] }: VariantProps & { others?: string[] }) {
  const { t } = useI18n();
  const s = t.products.selling;
  const names: Record<string, string> = { ean: s.ean, mpn: s.mpn };
  // Some kinds of codes come from imports and integrations.
  const kinds = [...new Set([...USUAL, ...Object.keys(variant.codes), ...others])];
  const common = { autoComplete: "off", spellCheck: false, optional: true } as const;
  return (
    <div className={css.pair}>
      <TextField
        {...common}
        label={s.sku}
        hint={s.skuHint}
        value={variant.sku}
        onChange={(sku) => edit({ sku }, "sku")}
        error={errorOf("sku")}
      />
      {kinds.map((k) => (
        <TextField
          key={k}
          {...common}
          label={names[k] ?? s.codeOf(k)}
          value={variant.codes[k] ?? ""}
          onChange={(v) => edit({ codes: { ...variant.codes, [k]: v } }, `codes.${k}`)}
          error={errorOf(`codes.${k}`)}
        />
      ))}
    </div>
  );
}

/** Weight and size, for the cost of delivery. */
export function Sizes({ variant, edit, errorOf }: VariantProps) {
  const { t } = useI18n();
  const s = t.products.selling;
  const names = { weight_g: s.weight, length_mm: s.length, width_mm: s.width, height_mm: s.height };
  return (
    <div className="stack-s">
      <h3>{s.size}</h3>
      <p className="small soft">{s.sizeAbout}</p>
      <div className={css.sizes}>
        {SIZES.map((k) => (
          <TextField
            key={k}
            label={names[k]}
            inputMode="decimal"
            autoComplete="off"
            value={variant[k]}
            onChange={(v) => edit({ [k]: v }, k)}
            error={errorOf(k)}
          />
        ))}
      </div>
    </div>
  );
}
