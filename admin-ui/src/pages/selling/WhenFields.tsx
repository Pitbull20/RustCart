import { useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { CheckField } from "../../ui/Field";
import { FoldCard } from "../../ui/FoldCard";
import type { WhenDraft } from "./draft";
import { Amounts, Countries, Mistake } from "./Fields";
import { useShop } from "./shop";
import { whenSummary } from "./summary";

/** A way of delivery or a way to pay that a condition may mention. */
export interface Named {
  id: string;
  label: Record<string, string>;
}
interface Props {
  title: string;
  /** As the server calls it. */
  at: string;
  value: WhenDraft;
  onChange: (change: Partial<WhenDraft>, at: string) => void;
  errors: FieldErrors;
  /** What else may be asked here besides sums. */
  countries?: boolean;
  shippings?: Named[];
  payments?: Named[];
  /** Is worth seeing at once. */
  start?: boolean;
}
export function WhenFields({ title, at, value: w, onChange, errors, countries, shippings, payments, start = false }: Props) {
  const { t } = useI18n();
  const s = t.selling.when;
  const { nameOf, around } = useShop();
  const all = [...(shippings ?? []), ...(payments ?? [])];
  const said = whenSummary(
    w,
    (id) => {
      const one = all.find((x) => x.id === id);
      return one && nameOf(one.label);
    },
    // Here amounts are still as they have been typed.
    { ...around, f: { ...around.f, money: (n, c) => `${n} ${c}` } },
  );
  return (
    <FoldCard
      title={title}
      summary={said.join("; ") || s.always}
      start={start || said.length > 0}
      wrong={Object.keys(errors).some((k) => k.startsWith(`${at}.`))}
    >
      <div className="stack">
        <Amounts
          at={`${at}.from`}
          label={s.from}
          value={w.from}
          onChange={(from, c) => onChange({ from }, `${at}.from.${c}`)}
          errors={errors}
          optional
        />
        <Amounts
          at={`${at}.below`}
          label={s.below}
          value={w.below}
          onChange={(below, c) => onChange({ below }, `${at}.below.${c}`)}
          errors={errors}
          optional
        />
        {(countries || w.countries.length > 0) && (
          <fieldset className="stack-s">
            <legend className="strong">{s.countries}</legend>
            <Countries
              label={s.countries}
              hint={w.countries.length ? undefined : s.countriesHint}
              value={w.countries}
              onChange={(next) => onChange({ countries: next }, `${at}.countries`)}
              error={errors[`${at}.countries`]}
            />
          </fieldset>
        )}
        {shippings && (
          <Ways
            title={s.shippings}
            all={shippings}
            value={w.shippings}
            onChange={(next) => onChange({ shippings: next }, `${at}.shippings`)}
            error={errors[`${at}.shippings`]}
          />
        )}
        {payments && (
          <Ways
            title={s.payments}
            all={payments}
            value={w.payments}
            onChange={(next) => onChange({ payments: next }, `${at}.payments`)}
            error={errors[`${at}.payments`]}
          />
        )}
      </div>
    </FoldCard>
  );
}

interface WaysProps {
  title: string;
  all: Named[];
  value: string[];
  onChange: (ids: string[]) => void;
  error?: string;
}
function Ways({ title, all, value, onChange, error }: WaysProps) {
  const { t } = useI18n();
  const { nameOf } = useShop();
  if (!all.length && !error) return null;
  return (
    <fieldset className="stack-s">
      <legend className="strong">{title}</legend>
      {all.map((x) => (
        <CheckField
          key={x.id}
          label={nameOf(x.label) || t.selling.nameless}
          value={value.includes(x.id)}
          // In the order of the list, and without those that have been deleted.
          onChange={(on) => onChange(all.map((y) => y.id).filter((id) => (id === x.id ? on : value.includes(id))))}
        />
      ))}
      {!all.some((x) => value.includes(x.id)) && <p className="small soft">{t.selling.when.any}</p>}
      <Mistake>{error}</Mistake>
    </fieldset>
  );
}
