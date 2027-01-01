import { ChevronRight, Plus, X } from "lucide-react";
import { useId, useState } from "react";
import type { Basis, ShippingKind } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import type { FieldErrors } from "../../lib/form";
import { Button, IconButton } from "../../ui/Button";
import { AreaField, CheckField, SelectField, TextField } from "../../ui/Field";
import { useReadOnly } from "../../ui/readOnly";
import { type AreaDraft, newArea, newStep, ofPickup, type StepDraft, type TariffDraft } from "./draft";
import { Amounts, Countries, Mistake } from "./Fields";
import css from "./selling.module.css";
import { useShop } from "./shop";

const BASES: Basis[] = ["flat", "weight", "items"];

interface Props {
  value: TariffDraft;
  kind: ShippingKind;
  /** `at` is the part that has been edited, as the server calls it. */
  onChange: (change: (t: TariffDraft) => TariffDraft, at: string) => void;
  errors: FieldErrors;
}
/**
 * Where it goes and for how much. One country for one price is two fields; weights, postcodes and places where it does
 * not go come only if they are asked for.
 */
export function TariffFields({ value: tariff, kind, onChange, errors }: Props) {
  const { t, f } = useI18n();
  const s = t.selling.tariff;
  const readOnly = useReadOnly();
  const pickup = kind === "pickup";
  const only = ofPickup(tariff);
  const edit = (n: number, change: (a: AreaDraft) => AreaDraft, at: string) =>
    onChange((x) => ({ ...x, areas: x.areas.map((a, i) => (i === n ? change(a) : a)) }), `tariff.areas.${n}${at && `.${at}`}`);
  return (
    <fieldset className="stack">
      <legend className={css.legend}>{s.title}</legend>
      <SelectField
        label={s.by}
        hint={tariff.by === "weight" ? s.weightHint : undefined}
        value={tariff.by}
        onChange={(by) => onChange((x) => ({ ...x, by: by as Basis }), "tariff.areas")}
      >
        {BASES.map((by) => (
          <option key={by} value={by}>
            {s.bys[by]}
          </option>
        ))}
      </SelectField>
      <Mistake>{errors["tariff.areas"]}</Mistake>
      {tariff.areas.map((area, n) =>
        pickup ? (
          n === only && (
            <Prices
              key={area.key}
              {...{ area, errors }}
              by={tariff.by}
              at={`tariff.areas.${n}`}
              onEdit={(c, at) => edit(n, c, at)}
            />
          )
        ) : (
          <section key={area.key} className={css.area} aria-label={s.area(f.number(n + 1))}>
            <Place
              {...{ area, errors }}
              at={`tariff.areas.${n}`}
              onEdit={(c, at) => edit(n, c, at)}
              remove={
                tariff.areas.length > 1 && !readOnly ? (
                  <IconButton
                    icon={X}
                    label={s.removeArea(f.number(n + 1))}
                    // Numbers of all places after it change, so nothing that was wrong can be trusted to be there still.
                    onClick={() => onChange((x) => ({ ...x, areas: x.areas.filter((_, i) => i !== n) }), "tariff.areas")}
                  />
                ) : null
              }
            />
            {!area.closed && (
              <Prices {...{ area, errors }} by={tariff.by} at={`tariff.areas.${n}`} onEdit={(c, at) => edit(n, c, at)} />
            )}
            <Exact {...{ area, errors }} at={`tariff.areas.${n}`} onEdit={(c, at) => edit(n, c, at)} />
          </section>
        ),
      )}
      {!pickup && !readOnly && (
        <div>
          <Button icon={Plus} onClick={() => onChange((x) => ({ ...x, areas: [...x.areas, newArea([])] }), "tariff.areas.new")}>
            {s.addArea}
          </Button>
        </div>
      )}
      <Amounts
        at="tariff.free_from"
        label={s.freeFrom}
        hint={s.freeFromHint}
        value={tariff.free_from}
        onChange={(free_from, c) => onChange((x) => ({ ...x, free_from }), `tariff.free_from.${c}`)}
        errors={errors}
        optional
      />
    </fieldset>
  );
}

interface PartProps {
  area: AreaDraft;
  at: string;
  onEdit: (change: (a: AreaDraft) => AreaDraft, at: string) => void;
  errors: FieldErrors;
}

function Place({ area, at, onEdit, errors, remove }: PartProps & { remove: React.ReactNode }) {
  const { t } = useI18n();
  const s = t.selling.tariff;
  return (
    <div className="stack-s">
      <div className={css.place}>
        <SelectField
          label={s.to}
          hint={area.rest ? s.restHint : undefined}
          value={area.rest ? "rest" : "chosen"}
          onChange={(v) => onEdit((a) => ({ ...a, rest: v === "rest" }), "countries")}
          error={area.rest ? errors[`${at}.countries`] : undefined}
        >
          <option value="chosen">{s.chosen}</option>
          <option value="rest">{s.rest}</option>
        </SelectField>
        {remove}
      </div>
      {!area.rest && (
        <Countries
          label={s.countries}
          value={area.countries}
          onChange={(countries) => onEdit((a) => ({ ...a, countries }), "countries")}
          error={errors[`${at}.countries`]}
        />
      )}
    </div>
  );
}

/** What is seldom needed. Opens by itself if there is something in it. */
function Exact({ area, at, onEdit, errors }: PartProps) {
  const { t } = useI18n();
  const s = t.selling.tariff;
  const id = useId();
  const wrong = errors[`${at}.postcodes`];
  const [open, setOpen] = useState(area.certain || area.closed);
  if (wrong && !open) setOpen(true);
  return (
    <div className="stack">
      <button type="button" className={css.unfold} aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}>
        <ChevronRight size={16} aria-hidden="true" />
        {s.exact}
      </button>
      <div id={id} className="stack" hidden={!open}>
        {!area.rest && (
          <CheckField
            label={s.certain}
            value={area.certain}
            onChange={(certain) => onEdit((a) => ({ ...a, certain }), "postcodes")}
          />
        )}
        {!area.rest && area.certain && (
          <AreaField
            label={s.postcodes}
            hint={s.postcodesHint}
            autoComplete="off"
            spellCheck={false}
            value={area.postcodes}
            onChange={(postcodes) => onEdit((a) => ({ ...a, postcodes }), "postcodes")}
            error={wrong}
          />
        )}
        <CheckField
          label={s.closed}
          hint={s.closedHint}
          value={area.closed}
          onChange={(closed) => onEdit((a) => ({ ...a, closed }), "")}
        />
      </div>
    </div>
  );
}

function Prices({ area, by, at, onEdit, errors }: PartProps & { by: Basis }) {
  const { t } = useI18n();
  const first = area.steps[0];
  if (by !== "flat") return <Steps {...{ area, by, at, onEdit, errors }} />;
  if (!first) return null;
  return (
    <Amounts
      at={`${at}.steps.0.amounts`}
      label={t.selling.price}
      hint={t.selling.amountHint}
      value={first.amounts}
      onChange={(amounts, c) =>
        onEdit((a) => ({ ...a, steps: a.steps.map((x, i) => (i === 0 ? { ...x, amounts } : x)) }), `steps.0.amounts.${c}`)
      }
      errors={{ ...errors, [`${at}.steps.0.amounts`]: errors[`${at}.steps.0.amounts`] ?? errors[`${at}.steps`] ?? "" }}
    />
  );
}

function Steps({ area, by, at, onEdit, errors }: PartProps & { by: "weight" | "items" }) {
  const { t, f } = useI18n();
  const s = t.selling.tariff;
  const readOnly = useReadOnly();
  const { currencies } = useShop();
  const [grows, setGrows] = useState(() => area.steps.some((x) => Object.values(x.per_unit).some((n) => n.trim())));
  const change = (n: number, part: (x: StepDraft) => Partial<StepDraft>, field: string) =>
    onEdit((a) => ({ ...a, steps: a.steps.map((x, i) => (i === n ? { ...x, ...part(x) } : x)) }), `steps.${n}.${field}`);
  const field = { inputMode: "decimal", autoComplete: "off", hideLabel: true } as const;
  return (
    <div className="stack">
      {/* biome-ignore-start lint/a11y/noRedundantRoles: browsers forget what a table is once its `display` is changed */}
      <table className={css.steps} role="table" aria-label={s.steps}>
        <thead role="rowgroup">
          <tr role="row">
            <th role="columnheader" scope="col">
              {s.from[by]}
            </th>
            {currencies.map((c) => (
              <th key={c} role="columnheader" scope="col">
                {t.selling.price}, {c}
              </th>
            ))}
            {grows &&
              currencies.map((c) => (
                <th key={c} role="columnheader" scope="col">
                  {s.over[by]}, {c}
                </th>
              ))}
            <th role="columnheader" scope="col">
              <span className="sr-only">{t.common.actions}</span>
            </th>
          </tr>
        </thead>
        <tbody role="rowgroup">
          {area.steps.map((x, n) => {
            const here = `${at}.steps.${n}`;
            return (
              <tr key={x.key} role="row">
                <td role="cell" data-label={s.from[by]}>
                  {n === 0 ? (
                    <span className={css.zero}>{s.zero[by]}</span>
                  ) : (
                    <TextField
                      {...field}
                      label={s.from[by]}
                      value={x.from}
                      onChange={(from) => change(n, () => ({ from }), "from")}
                      error={errors[`${here}.from`]}
                    />
                  )}
                </td>
                {currencies.map((c, i) => (
                  <td key={c} role="cell" data-label={`${t.selling.price}, ${c}`}>
                    <TextField
                      {...field}
                      label={`${t.selling.price}, ${c}`}
                      value={x.amounts[c] ?? ""}
                      onChange={(v) => change(n, (was) => ({ amounts: { ...was.amounts, [c]: v } }), `amounts.${c}`)}
                      error={errors[`${here}.amounts.${c}`] ?? (i === 0 ? errors[`${here}.amounts`] : undefined)}
                    />
                  </td>
                ))}
                {grows &&
                  currencies.map((c) => (
                    <td key={c} role="cell" data-label={`${s.over[by]}, ${c}`}>
                      <TextField
                        {...field}
                        label={`${s.over[by]}, ${c}`}
                        value={x.per_unit[c] ?? ""}
                        onChange={(v) => change(n, (was) => ({ per_unit: { ...was.per_unit, [c]: v } }), `per_unit.${c}`)}
                        error={errors[`${here}.per_unit.${c}`]}
                      />
                    </td>
                  ))}
                <td role="cell" className={css.stepEnd}>
                  {n > 0 && !readOnly && (
                    <IconButton
                      icon={X}
                      label={s.removeStep(f.number(n + 1))}
                      onClick={() => onEdit((a) => ({ ...a, steps: a.steps.filter((_, i) => i !== n) }), "steps")}
                    />
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      {/* biome-ignore-end lint/a11y/noRedundantRoles: see above */}
      <Mistake>{errors[`${at}.steps`]}</Mistake>
      {!readOnly && (
        <div className="row">
          <Button icon={Plus} onClick={() => onEdit((a) => ({ ...a, steps: [...a.steps, newStep()] }), "steps.new")}>
            {s.addStep}
          </Button>
        </div>
      )}
      <CheckField
        label={s.grows[by]}
        value={grows}
        onChange={(on) => {
          setGrows(on);
          if (!on) onEdit((a) => ({ ...a, steps: a.steps.map((x) => ({ ...x, per_unit: {} })) }), "steps.per_unit");
        }}
      />
      <p className="small soft">{t.selling.amountHint}</p>
    </div>
  );
}
