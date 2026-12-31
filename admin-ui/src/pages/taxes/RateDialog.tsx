import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { compare, places, plain } from "../../lib/decimal";
import { type FieldErrors, useForm } from "../../lib/form";
import { Combo } from "../../ui/Combo";
import { CheckField, FieldError, TextField } from "../../ui/Field";
import { toast } from "../../ui/Toasts";
import { useKnown } from "../stores/known";
import { EntryDialog } from "./EntryDialog";

interface Props {
  /** `null` for a new one. */
  rate: api.TaxRate | null;
  classes: api.TaxClass[];
  onClose: () => void;
}
/** How exact and how large the server allows a rate to be. */
const isPercent = (typed: string) => {
  const n = plain(typed);
  return n !== null && places(n) <= 6 && compare(n, "999") <= 0;
};

export function RateDialog({ rate, classes, onClose }: Props) {
  const { t, f } = useI18n();
  const x = t.shop.taxes;
  const { countries } = useKnown();
  const form = useForm({
    initial: {
      name: rate?.name ?? "",
      country: rate?.country ?? (null as string | null),
      percent: rate ? f.typed(rate.percent) : "",
      // The standard one goes first, and most shops have no other.
      classes: rate?.classes ?? classes.slice(0, 1).map((c) => c.id),
    },
    required: ["name", "country", "percent"],
    check: ({ percent }): FieldErrors => (percent.trim() && !isPercent(percent) ? { percent: x.percentBad } : {}),
    async submit(v) {
      const body = { name: v.name, country: v.country ?? "", percent: plain(v.percent) ?? v.percent, classes: v.classes };
      if (rate) await api.updateRate({ id: rate.id, body });
      else await api.createRate({ body });
    },
    messages: { bad_number: x.percentBad },
    done() {
      toast({ kind: "ok", text: rate ? x.saved : x.created });
      onClose();
    },
  });
  const chosen = form.values.classes;
  return (
    <EntryDialog
      title={rate ? x.edit(rate.name) : x.add}
      form={form}
      entry={rate && { kind: "tax_rate", id: rate.id }}
      create={x.add}
      remove={
        rate
          ? { run: () => api.deleteRate({ id: rate.id }), title: x.deleteTitle(rate.name), text: x.deleteText, done: x.deleted }
          : undefined
      }
      onClose={onClose}
    >
      <TextField label={x.name} hint={x.nameHint} autoComplete="off" {...form.field("name")} />
      <Combo label={x.country} placeholder={t.common.choose} choices={countries} {...form.field("country")} />
      <TextField label={x.percent} inputMode="decimal" autoComplete="off" {...form.field("percent")} />
      <fieldset className="stack-s">
        <legend className="strong">{x.classes}</legend>
        {classes.map((c) => (
          <CheckField
            key={c.id}
            label={c.name}
            value={chosen.includes(c.id)}
            onChange={(on) => form.set("classes", on ? [...chosen, c.id] : chosen.filter((id) => id !== c.id))}
          />
        ))}
        {!chosen.length && <p className="small soft">{x.noClasses}</p>}
        <FieldError>{form.error("classes")}</FieldError>
      </fieldset>
    </EntryDialog>
  );
}
