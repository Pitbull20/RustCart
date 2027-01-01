import type { ChargeKind } from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { SelectField, TextField } from "../../ui/Field";
import { Form } from "../../ui/Page";
import { checkExtra, type ExtraDraft, extraOf, onlyKnown, readExtra } from "./draft";
import { Amounts, TaxClassField, TextFields } from "./Fields";
import { useShop } from "./shop";
import { type EntryProps, useEntry } from "./useEntry";
import { type Named, WhenFields } from "./WhenFields";

const KINDS: ChargeKind[] = ["handling", "low_order", "payment", "other"];

interface Props extends EntryProps<ExtraDraft> {
  shippings: Named[];
  payments: Named[];
}
export function ExtraDialog({ shippings, payments, ...p }: Props) {
  const { t, f } = useI18n();
  const s = t.selling;
  const x = s.extras;
  const { rules, currencies, nameOf } = useShop();
  const { form, lang, setLang, close } = useEntry({
    ...p,
    check: (v) => checkExtra(v, rules),
    clean: (v) => readExtra(extraOf(onlyKnown(v, shippings, payments), currencies), f.typed),
  });
  const v = form.values;
  const name = nameOf(p.value.label);
  return (
    <Dialog title={name ? x.edit(name) : x.add} onClose={close} wide>
      <Form form={form} action={t.common.done} always extra={<Button onClick={close}>{t.common.cancel}</Button>}>
        <SelectField
          label={x.kind}
          hint={x.kindAbout[v.kind]}
          value={v.kind}
          onChange={(kind) => form.update("kind", () => kind as ChargeKind, "rule.kind")}
          error={form.errors["rule.kind"]}
        >
          {KINDS.map((k) => (
            <option key={k} value={k}>
              {x.kinds[k]}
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
              hint: x.nameHint,
              value: v.label,
              onChange: (label) => form.update("label", () => label, `label.${lang}`),
              max: 100,
            },
          ]}
        />
        <Amounts
          at="rule.amounts"
          label={x.amount}
          hint={currencies.length > 1 ? x.amountHint : undefined}
          value={v.amounts}
          onChange={(amounts) => form.update("amounts", () => amounts, "rule.amounts")}
          errors={form.errors}
        />
        <TextField
          label={x.percent}
          hint={x.percentHint}
          optional
          inputMode="decimal"
          autoComplete="off"
          value={v.percent}
          onChange={(percent) => {
            form.update("percent", () => percent, "rule.percent");
            // Either of them will do.
            form.update("percent", () => percent, "rule.amounts");
          }}
          error={form.errors["rule.percent"]}
        />
        <TaxClassField value={v.tax_class} onChange={(id) => form.set("tax_class", id)} error={form.errors.tax_class} />
        <WhenFields
          // For these two the condition is what makes them what they are.
          key={v.kind}
          start={v.kind === "low_order" || v.kind === "payment"}
          title={s.when.add}
          at="rule.when"
          value={v.when}
          onChange={(change, at) => form.update("when", (w) => ({ ...w, ...change }), at)}
          errors={form.errors}
          countries
          shippings={shippings}
          payments={payments}
        />
      </Form>
    </Dialog>
  );
}
