import { useQuery } from "@tanstack/react-query";
import { X } from "lucide-react";
import { useMemo, useState } from "react";
import type { OptionType } from "../../../api/client.gen";
import { optionsQuery } from "../../../api/queries";
import { useI18n } from "../../../i18n";
import { useAction } from "../../../lib/action";
import { Button, IconButton } from "../../../ui/Button";
import { Callout, Problem } from "../../../ui/Callout";
import { Chips, Combo } from "../../../ui/Combo";
import { Dialog, DialogActions } from "../../../ui/Dialog";
import { CheckField } from "../../../ui/Field";
import { useCatalog } from "../../catalog/Catalog";
import { splitNames } from "../../catalog/values";
import { type Axis, axesOf, combine, countOf, MAX_VARIANTS, withoutOptions } from "./combine";
import { isPriced, type VariantDraft } from "./draft";
import css from "./Generator.module.css";
import { useNewValues } from "./newValues";

const MAX_OPTIONS = 5;
interface Props {
  options: string[];
  variants: VariantDraft[];
  /** Whether this person may change prices. A variant with a price cannot be removed or split by others. */
  pricing: boolean;
  onDone: (options: string[], variants: VariantDraft[]) => void;
  onClose: () => void;
}

/** Choosing options and values. Every combination becomes a variant; those that exist keep what they have. */
export function Generator({ options, variants, pricing, onDone, onClose }: Props) {
  const { t, f } = useI18n();
  const g = t.products.generator;
  const { nameOf } = useCatalog();
  const known = useQuery(optionsQuery).data ?? [];
  const make = useNewValues();
  const [axes, setAxes] = useState<Axis[]>(() => axesOf(options, variants));
  const [withAbsent, setWithAbsent] = useState(false);
  /** Values that cannot be taken away. If there are any, the set of options cannot be changed either. */
  const locked = useMemo(() => new Set(pricing ? [] : variants.filter(isPriced).flatMap((v) => v.values)), [pricing, variants]);
  const add = (option: string) => setAxes((all) => [...all, { option, values: [] }]);
  const create = useAction(make.option, add, { inline: true });

  const count = countOf(axes);
  const tooMany = count > MAX_VARIANTS;
  const ready = axes.length > 0 && count > 0 && !tooMany;
  const result = useMemo(
    () => (ready ? combine(axes, options, variants, { withAbsent, withPrices: pricing }) : null),
    [ready, axes, options, variants, withAbsent, pricing],
  );
  const free = known.filter((o) => !axes.some((a) => a.option === o.id));
  return (
    <Dialog title={g.title} onClose={onClose} wide>
      <div className="stack">
        <p className="soft">{g.intro}</p>
        {locked.size > 0 && <Callout tone="info">{g.locked}</Callout>}
        {axes.map((axis) => {
          const option = known.find((o) => o.id === axis.option);
          return (
            option && (
              <AxisFields
                key={axis.option}
                {...{ axis, option }}
                onChange={(values) => setAxes((all) => all.map((a) => (a.option === axis.option ? { ...a, values } : a)))}
                locked={locked}
                onRemove={locked.size ? undefined : () => setAxes((all) => all.filter((a) => a.option !== axis.option))}
              />
            )
          );
        })}
        {axes.length < MAX_OPTIONS && !locked.size && (
          <Combo
            // A new one after each choice, so that the focus goes to the values of what has been chosen.
            key={axes.length}
            label={axes.length ? g.addOption : g.option}
            placeholder={g.optionPlaceholder}
            choices={free.map((o) => ({ id: o.id, name: nameOf(o.label) }))}
            value={null}
            onChange={(id) => id && add(id)}
            create={{ label: g.createOption, run: create.run }}
          />
        )}
        <Problem error={create.problem} />
        {tooMany && <Callout tone="bad">{g.tooMany(f.number(MAX_VARIANTS))}</Callout>}
        {result && (
          <Callout tone={result.gone ? "warn" : "info"}>
            <p role="status">{g.result(result.variants.length, result.fresh)}</p>
            {result.gone > 0 && <p>{g.gone(result.gone)}</p>}
            {(result.absent > 0 || withAbsent) && (
              <CheckField label={g.missing(result.absent)} hint={g.missingHint} value={withAbsent} onChange={setWithAbsent} />
            )}
          </Callout>
        )}
      </div>
      <DialogActions>
        {options.length > 0 && !locked.size && (
          <Button title={g.simpleHint} onClick={() => onDone([], withoutOptions(variants))}>
            {g.simple}
          </Button>
        )}
        <Button onClick={onClose}>{t.common.cancel}</Button>
        <Button
          look="main"
          idle={!result?.variants.length}
          onClick={() =>
            result &&
            onDone(
              axes.map((a) => a.option),
              result.variants,
            )
          }
        >
          {g.apply}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

interface AxisProps {
  axis: Axis;
  option: OptionType;
  /** Values that have to stay. */
  locked: Set<string>;
  onChange: (values: string[]) => void;
  onRemove?: () => void;
}
function AxisFields({ axis, option, locked, onChange, onRemove }: AxisProps) {
  const { t } = useI18n();
  const g = t.products.generator;
  const { nameOf } = useCatalog();
  const make = useNewValues();
  const name = nameOf(option.label);
  /** In the order of the option itself, whatever the order of choosing. Values made just now go to the end. */
  const put = (values: string[]) => {
    const place = (id: string) => {
      const n = option.values.findIndex((v) => v.id === id);
      return n < 0 ? option.values.length : n;
    };
    onChange([...new Set(values)].sort((a, b) => place(a) - place(b)));
  };
  const create = useAction(
    (text: string) => make.optionValues(option.id, text),
    (ids) => put([...axis.values, ...ids]),
    { inline: true },
  );
  const icon = (swatch?: string | null) => swatch && <span className={css.swatch} style={{ background: swatch }} />;
  const choices = option.values.map((v) => ({ id: v.id, name: nameOf(v.label), icon: icon(v.swatch) }));
  const left = choices.filter((c) => !axis.values.includes(c.id));
  return (
    <section className={css.axis} aria-label={name}>
      <div className="spread">
        <h3>{name}</h3>
        {onRemove && <IconButton label={g.removeOption(name)} icon={X} onClick={onRemove} />}
      </div>
      <Chips
        label={g.valuesOf(name)}
        items={axis.values.flatMap((id) => choices.find((c) => c.id === id) ?? [])}
        onRemove={(id) => put(axis.values.filter((v) => v !== id))}
        fixed={(id) => locked.has(id)}
      />
      <div className={css.add}>
        <Combo
          label={g.valuesOf(name)}
          hideLabel
          wide
          placeholder={g.addValues}
          hint={axis.values.length ? undefined : `${g.noValues} ${t.catalog.options.addSeveral}`}
          choices={left}
          value={null}
          onChange={(id) => id && put([...axis.values, id])}
          create={{
            label: (text) => g.createValues(splitNames(text).join(", ")),
            run: create.run,
          }}
        />
        {left.length > 1 && <Button onClick={() => put(option.values.map((v) => v.id))}>{g.addAll}</Button>}
      </div>
      <Problem error={create.problem} />
    </section>
  );
}
