import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { shippingNamesQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { CheckField, FieldError, SelectField, TextField } from "../../ui/Field";
import { FoldCard } from "../../ui/FoldCard";
import { LangTabs } from "../../ui/LangTabs";
import { Card, Columns } from "../../ui/Page";
import { useCatalog } from "../catalog/Catalog";
import { LabelField } from "../catalog/LabelField";
import { useStores } from "../catalog/StoresField";
import { fromLocal, toLocal } from "../content/blocks";
import { KINDS, type Kind, type PromotionDraft } from "./draft";
import { Goods } from "./Goods";

interface Props {
  form: FormOf<PromotionDraft>;
  lang: string;
  onLang: (lang: string) => void;
  /** About the codes that are there already. */
  codes?: ReactNode;
}
export function PromotionFields({ form, lang, onLang, codes }: Props) {
  const { t } = useI18n();
  const p = t.sales.promotions;
  const { languages } = useCatalog();
  const v = form.values;
  form.zone("label");
  form.zone("conditions.goods");
  form.zone("conditions.except");
  const wrongIn = (at: RegExp) => Object.keys(form.errors).some((k) => at.test(k));
  const excepted = Object.values(v.except).flat().length;
  const number = { inputMode: "decimal", autoComplete: "off" } as const;
  return (
    <Columns
      side={
        <>
          <Card>
            <SelectField label={p.status} {...form.field("status")}>
              {(["draft", "active", "archived"] as const).map((s) => (
                <option key={s} value={s}>
                  {p.statuses[s]}
                </option>
              ))}
            </SelectField>
          </Card>
          <Stores form={form} />
        </>
      }
    >
      <Card>
        <div className="stack">
          <TextField label={p.name} hint={p.nameHint} autoComplete="off" wide {...form.field("name")} required />
          <LangTabs
            languages={languages}
            value={lang}
            onChange={onLang}
            filled={(l) => !!v.label[l]?.trim()}
            wrong={(l) => !!form.errors[`label.${l}`]}
          />
          <LabelField
            label={p.label}
            hint={p.labelHint}
            value={v.label}
            onChange={(label) => form.update("label", () => label, `label.${lang}`)}
            lang={lang}
            errors={form.errors}
          />
        </div>
      </Card>
      <Card title={p.gives}>
        <div className="stack">
          <SelectField label={p.gives} hideLabel value={v.kind} onChange={(k) => form.set("kind", k as Kind)}>
            {KINDS.map((k) => (
              <option key={k} value={k}>
                {p.kinds[k]}
              </option>
            ))}
          </SelectField>
          <Effect form={form} />
        </div>
      </Card>
      <Card title={p.how}>
        <div className="stack">
          <SelectField
            label={p.how}
            hideLabel
            value={v.requires_code ? "code" : "self"}
            onChange={(how) => form.set("requires_code", how === "code")}
          >
            <option value="self">{p.byItself}</option>
            <option value="code">{p.byCode}</option>
          </SelectField>
          {(v.requires_code || form.base.code || v.code) && (
            <TextField
              label={p.code}
              hint={v.requires_code ? p.codeHint : p.codeWaits}
              autoComplete="off"
              spellCheck={false}
              {...form.field("code")}
            />
          )}
          {v.requires_code && codes}
        </div>
      </Card>
      <Card title={p.what}>
        <div className="stack">
          <SelectField
            label={p.what}
            hideLabel
            value={v.certain ? "chosen" : "all"}
            onChange={(w) => form.set("certain", w === "chosen")}
          >
            <option value="all">{p.everything}</option>
            <option value="chosen">{p.chosen}</option>
          </SelectField>
          {v.certain && (
            <Goods
              value={v.goods}
              onChange={(goods) => form.update("goods", () => goods, "conditions.goods")}
              error={Object.entries(form.errors).find(([k]) => k.startsWith("conditions.goods"))?.[1]}
            />
          )}
        </div>
      </Card>
      <FoldCard
        title={p.except}
        summary={excepted ? p.things(excepted) : p.nothing}
        start={false}
        wrong={wrongIn(/^conditions\.except/)}
      >
        <p className="small soft">{p.exceptAbout}</p>
        <Goods
          value={v.except}
          onChange={(except) => form.update("except", () => except, "conditions.except")}
          error={Object.entries(form.errors).find(([k]) => k.startsWith("conditions.except"))?.[1]}
        />
      </FoldCard>
      <Card title={p.conditions}>
        <div className="stack">
          <Money form={form} field="min_total" at="conditions.min_total" label={p.minTotal} optional />
          <TextField
            label={p.minQty}
            optional
            {...number}
            value={v.min_qty}
            onChange={(n) => form.update("min_qty", () => n, "conditions.min_qty")}
            error={form.error("conditions.min_qty")}
          />
        </div>
      </Card>
      <Card title={p.limits}>
        <div className="stack">
          <DateField form={form} field="starts_at" label={p.starts} />
          <DateField form={form} field="ends_at" label={p.ends} />
          <TextField label={p.limitTotal} optional inputMode="numeric" autoComplete="off" {...form.field("limit_total")} />
          <TextField
            label={p.limitPerCustomer}
            hint={p.limitsLater}
            optional
            inputMode="numeric"
            autoComplete="off"
            {...form.field("limit_per_customer")}
          />
          {v.kind !== "free_delivery" && <CheckField label={p.alone} hint={p.aloneHint} {...form.field("alone")} />}
          <TextField label={p.priority} hint={p.priorityHint} optional autoComplete="off" {...form.field("priority")} />
        </div>
      </Card>
    </Columns>
  );
}

function Effect({ form }: { form: FormOf<PromotionDraft> }) {
  const { t } = useI18n();
  const p = t.sales.promotions;
  const v = form.values;
  const wire = (field: "percent" | "take" | "free", at: string) => ({
    value: v[field],
    onChange: (n: string) => form.update(field, () => n, at),
    autoComplete: "off",
  });
  if (v.kind === "percent") {
    return (
      <TextField
        label={p.percent}
        inputMode="decimal"
        {...wire("percent", "effect.percent")}
        error={form.error("effect.percent")}
      />
    );
  }
  if (v.kind === "free") {
    return (
      <>
        <div className="row">
          <TextField label={p.take} inputMode="numeric" {...wire("take", "effect.take")} error={form.error("effect.take")} />
          <TextField label={p.free} inputMode="numeric" {...wire("free", "effect.take")} />
        </div>
        <p className="small soft">{p.freeHint}</p>
      </>
    );
  }
  if (v.kind === "free_delivery") return <Methods form={form} />;
  return <Money form={form} field="amounts" at="effect.amounts" label={p.off} />;
}

/** Which ways of delivery are free. Every store has ways of its own. */
function Methods({ form }: { form: FormOf<PromotionDraft> }) {
  const { t } = useI18n();
  const p = t.sales.promotions;
  const { nameOf } = useCatalog();
  const stores = useStores() ?? [];
  const all = useQuery(shippingNamesQuery);
  const chosen = form.values.methods;
  const known = all.data ?? [];
  const set = (id: string, on: boolean) =>
    form.update("methods", (ids) => (on ? [...ids, id] : ids.filter((x) => x !== id)), "effect.methods");
  const line = (id: string, name: string) => (
    <CheckField key={id} label={name} value={chosen.includes(id)} onChange={(on) => set(id, on)} />
  );
  const storeOf = (id: string) => (stores.length > 1 ? stores.find((s) => s.id === id)?.name : undefined);
  return (
    <fieldset className="stack-s">
      <legend className="strong">{p.methods}</legend>
      <p className="small soft">{all.data && !known.length ? p.noMethods : p.methodsHint}</p>
      {known.map((m) => line(m.id, [storeOf(m.store), nameOf(m.label)].filter(Boolean).join(": ")))}
      {/* Has been deleted since then: without it on the list nobody could take it off. */}
      {all.data && chosen.filter((id) => !known.some((m) => m.id === id)).map((id) => line(id, t.content.gone))}
      <FieldError>{form.error("effect.methods")}</FieldError>
    </fieldset>
  );
}

interface MoneyProps {
  form: FormOf<PromotionDraft>;
  field: "amounts" | "min_total";
  at: string;
  label: (currency: string) => string;
  optional?: boolean;
}
/** An amount in every currency of the shop. */
function Money({ form, field, at, label, optional }: MoneyProps) {
  const { currencies } = useCatalog();
  const all = form.values[field];
  return currencies.map((c, n) => (
    <TextField
      key={c.code}
      label={label(c.code)}
      inputMode="decimal"
      autoComplete="off"
      optional={optional || n > 0}
      value={all[c.code] ?? ""}
      onChange={(v) => form.update(field, (was) => ({ ...was, [c.code]: v }), `${at}.${c.code}`)}
      // "At least one of them" is a mistake of the whole group, and somebody has to show it.
      error={form.error(`${at}.${c.code}`) ?? (n === 0 ? form.error(at) : undefined)}
    />
  ));
}
function DateField({ form, field, label }: { form: FormOf<PromotionDraft>; field: "starts_at" | "ends_at"; label: string }) {
  return (
    <TextField
      label={label}
      type="datetime-local"
      optional
      value={toLocal(form.values[field])}
      onChange={(v) => form.set(field, fromLocal(v))}
      error={form.error(field)}
    />
  );
}
/** None of them means all, also those that will be opened later. */
function Stores({ form }: { form: FormOf<PromotionDraft> }) {
  const { t } = useI18n();
  const p = t.sales.promotions;
  const all = useStores() ?? [];
  const { stores, chosen } = form.values;
  const wrong = form.error("stores");
  if (all.length < 2 && !chosen) return null;
  return (
    <Card title={p.stores}>
      <div className="stack-s">
        <CheckField label={p.everyStore} value={!chosen} onChange={(on) => form.set("chosen", !on)} />
        {chosen &&
          all.map((s) => (
            <CheckField
              key={s.id}
              label={s.name}
              value={stores.includes(s.id)}
              onChange={(on) => form.set("stores", on ? [...stores, s.id] : stores.filter((x) => x !== s.id))}
            />
          ))}
        {wrong && <FieldError>{wrong}</FieldError>}
      </div>
    </Card>
  );
}
