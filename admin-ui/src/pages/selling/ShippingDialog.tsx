import type { ShippingKind } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { SelectField, TextField } from "../../ui/Field";
import { FoldCard } from "../../ui/FoldCard";
import { Form } from "../../ui/Page";
import { checkShipping, readShipping, type ShippingDraft, shippingOf } from "./draft";
import { TaxClassField, TextFields } from "./Fields";
import { useShop } from "./shop";
import { TariffFields } from "./TariffFields";
import { type EntryProps, useEntry } from "./useEntry";
import { WhenFields } from "./WhenFields";

const KINDS: ShippingKind[] = ["branch", "address", "pickup"];

export function ShippingDialog(p: EntryProps<ShippingDraft>) {
  const { t, f } = useI18n();
  const s = t.selling;
  const { rules, currencies, nameOf, classes } = useShop();
  const { form, lang, setLang, close } = useEntry({
    ...p,
    check: (v) => checkShipping(v, rules),
    clean: (v) => readShipping(shippingOf(v, currencies), f.typed),
  });
  const v = form.values;
  const pickup = v.kind === "pickup";
  const name = nameOf(p.value.label);
  const classOf = classes.length > 1 ? classes.find((c) => c.id === v.tax_class)?.name : undefined;
  const more = [classOf && s.className(classOf), v.tariff.max_weight.trim() && s.summary.upTo(v.tariff.max_weight)];
  return (
    <Dialog title={name ? s.shippings.edit(name) : s.shippings.add} onClose={close} wide>
      <Form form={form} action={t.common.done} always extra={<Button onClick={close}>{t.common.cancel}</Button>}>
        <SelectField
          label={s.shippings.kind}
          hint={s.shippings.kindAbout[v.kind]}
          value={v.kind}
          onChange={(kind) => form.update("kind", () => kind as ShippingKind, "tariff")}
        >
          {KINDS.map((k) => (
            <option key={k} value={k}>
              {s.shippings.kinds[k]}
            </option>
          ))}
        </SelectField>
        <TextFields
          lang={lang}
          onLang={setLang}
          errors={form.errors}
          all={[
            {
              at: "label",
              label: s.name,
              hint: s.shippings.nameHint,
              value: v.label,
              onChange: (label) => form.update("label", () => label, `label.${lang}`),
              max: 100,
            },
            {
              at: "note",
              label: pickup ? s.shippings.where : s.note,
              hint: pickup ? s.shippings.whereHint : s.shippings.noteHint,
              value: v.note,
              onChange: (note) => form.update("note", () => note, `note.${lang}`),
              long: pickup,
              max: 1000,
            },
          ]}
        />
        <TariffFields
          value={v.tariff}
          kind={v.kind}
          onChange={(change, at) => form.update("tariff", change, at)}
          errors={form.errors}
        />
        <WhenFields
          title={s.when.offer}
          at="when"
          value={v.when}
          onChange={(change, at) => form.update("when", (w) => ({ ...w, ...change }), at)}
          errors={form.errors}
        />
        <FoldCard
          title={s.more}
          summary={more.filter(Boolean).join("; ") || s.tariff.maxWeight}
          start={!!v.tariff.max_weight}
          wrong={!!(form.errors["tariff.max_weight"] || form.errors.tax_class)}
        >
          <div className="stack">
            <TextField
              label={s.tariff.maxWeight}
              hint={s.tariff.maxWeightHint}
              optional
              inputMode="decimal"
              autoComplete="off"
              value={v.tariff.max_weight}
              onChange={(max_weight) => form.update("tariff", (x) => ({ ...x, max_weight }), "tariff.max_weight")}
              error={form.errors["tariff.max_weight"]}
            />
            <TaxClassField value={v.tax_class} onChange={(id) => form.set("tax_class", id)} error={form.errors.tax_class} />
          </div>
        </FoldCard>
      </Form>
    </Dialog>
  );
}
