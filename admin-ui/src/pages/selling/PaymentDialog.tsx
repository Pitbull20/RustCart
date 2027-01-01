import { useQuery } from "@tanstack/react-query";
import type { PaymentKind } from "../../api/client.gen";
import { paymentProvidersQuery } from "../../api/queries";
import { useI18n } from "../../i18n";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { SelectField, TextField } from "../../ui/Field";
import { Form } from "../../ui/Page";
import { checkPayment, onlyKnown, type PaymentDraft, paymentOf, readPayment } from "./draft";
import { TextFields } from "./Fields";
import { ProviderFields } from "./ProviderFields";
import { useShop } from "./shop";
import { type EntryProps, useEntry } from "./useEntry";
import { type Named, WhenFields } from "./WhenFields";

const KINDS: PaymentKind[] = ["cod", "invoice", "module"];

export function PaymentDialog({ shippings, ...p }: EntryProps<PaymentDraft> & { shippings: Named[] }) {
  const { t, f } = useI18n();
  const s = t.selling;
  const x = s.payments;
  const { store, rules, currencies, nameOf } = useShop();
  const { form, lang, setLang, close } = useEntry({
    ...p,
    check: (v) => checkPayment(v, rules),
    clean: (v) => readPayment(paymentOf(onlyKnown(v, shippings, []), currencies), f.typed),
  });
  const v = form.values;
  const name = nameOf(p.value.label);
  const invoice = v.kind === "invoice";
  const online = v.kind === "module";
  const providers = useQuery({ ...paymentProvidersQuery(store.id), enabled: online });
  // Who takes the money online says it all on a page of their own.
  const told = !online && Object.values(v.instructions).some((text) => text.trim());
  return (
    <Dialog title={name ? x.edit(name) : x.add} onClose={close} wide>
      <Form form={form} action={t.common.done} always extra={<Button onClick={close}>{t.common.cancel}</Button>}>
        <SelectField
          label={x.kind}
          hint={x.kindAbout[v.kind]}
          value={v.kind}
          onChange={(kind) => form.set("kind", kind as PaymentKind)}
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
            {
              at: "note",
              label: s.note,
              hint: x.noteHint,
              value: v.note,
              onChange: (note) => form.update("note", () => note, `note.${lang}`),
              max: 1000,
            },
            ...(invoice || told
              ? [
                  {
                    at: "instructions",
                    label: x.instructions,
                    hint: told ? x.instructionsHint : x.instructionsNeeded,
                    value: v.instructions,
                    onChange: (text: Record<string, string>) => form.update("instructions", () => text, `instructions.${lang}`),
                    long: true,
                    max: 2000,
                  },
                ]
              : []),
          ]}
        />
        {online && (
          <ProviderFields
            providers={providers}
            provider={v.provider}
            method={v.method}
            onChange={(provider, method) => {
              form.update("provider", () => provider);
              form.set("method", method);
            }}
            error={form.error("provider")}
          />
        )}
        {online && (
          <TextField
            label={x.wait}
            hint={x.waitHint}
            optional
            inputMode="numeric"
            autoComplete="off"
            {...form.field("hold_minutes")}
          />
        )}
        {invoice && (
          <TextField
            label={x.hold}
            hint={x.holdHint}
            optional
            inputMode="numeric"
            autoComplete="off"
            {...form.field("hold_days")}
          />
        )}
        <WhenFields
          title={s.when.offer}
          at="when"
          value={v.when}
          onChange={(change, at) => form.update("when", (w) => ({ ...w, ...change }), at)}
          errors={form.errors}
          countries
          shippings={shippings}
        />
      </Form>
    </Dialog>
  );
}
