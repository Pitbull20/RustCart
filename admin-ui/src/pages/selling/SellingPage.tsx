import { useQuery } from "@tanstack/react-query";
import { CreditCard, Truck } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { paymentProvidersQuery, sellingQuery } from "../../api/queries";
import { useCanIn } from "../../app/access";
import { useI18n } from "../../i18n";
import { named } from "../../lib/describe";
import type { FieldErrors } from "../../lib/form";
import { Badge } from "../../ui/Bits";
import { ask } from "../../ui/Dialog";
import { FieldError } from "../../ui/Field";
import { Form, Loaded } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { ByStore } from "../stores/ByStore";
import { Abroad, Checkout } from "./Checkout";
import {
  checkShop,
  type ExtraDraft,
  extraOf,
  inputOf,
  LISTS,
  type ListName,
  mergeSelling,
  newExtra,
  newPayment,
  newShipping,
  type PaymentDraft,
  paymentOf,
  placeOf,
  readSelling,
  type SellingDraft,
  type ShippingDraft,
  shippingOf,
} from "./draft";
import { ExtraDialog } from "./ExtraDialog";
import { Methods } from "./Methods";
import { PaymentDialog } from "./PaymentDialog";
import { ShippingDialog } from "./ShippingDialog";
import { ShopGate, useShop } from "./shop";
import { extraSummary, providerOf, tariffSummary, whenSummary } from "./summary";

export default function SellingPage() {
  const { t } = useI18n();
  return (
    <ByStore title={t.selling.title} intro={t.selling.intro}>
      {(store) => (
        <ShopGate store={store}>
          <Selling store={store.id} />
        </ShopGate>
      )}
    </ByStore>
  );
}
function Selling({ store }: { store: string }) {
  const selling = useQuery(sellingQuery(store));
  return <Loaded query={selling}>{(s) => <SellingForm selling={s} />}</Loaded>;
}

/** What is open in a dialog: one that is there already, or a new one. */
type Open = {
  [L in ListName]: { list: L; value: SellingDraft[L][number]; mistakes?: FieldErrors };
}[ListName];

function SellingForm({ selling }: { selling: api.Selling }) {
  const { t, f, lang } = useI18n();
  const s = t.selling;
  const { store, currencies, classes, nameOf, rules, around } = useShop();
  const { id } = store;
  const editable = useCanIn()(id, "checkout.write");
  const { queryKey } = sellingQuery(id);
  const [open, setOpen] = useState<Open | null>(null);
  /** Where the server has found a mistake. The form does not exist yet when it is told what to do about them. */
  const [found, setFound] = useState<ReturnType<typeof placeOf>>(null);
  const { form, stale } = useVersionedForm<api.Selling, SellingDraft>({
    view: selling,
    query: { queryKey, queryFn: ({ signal }) => api.getSelling({ id }, signal) },
    read: (x) => readSelling(x, f.typed),
    merge: mergeSelling,
    saved: s.saved,
    hold: open !== null,
    check: (v) => checkShop(v, rules.words),
    explain: (e) => (e.code === "too_many" && e.field?.endsWith(".postcodes") ? s.mistakes.manyCodes : undefined),
    failed: (fields) => setFound(placeOf(fields)),
    save: (_, version, all) => api.saveSelling({ id, body: { version, selling: inputOf(all, currencies) } }),
  });
  for (const list of LISTS) form.zone(list);
  const v = form.values;
  const providers = useQuery({ ...paymentProvidersQuery(id), enabled: v.payments.some((m) => m.kind === "module") }).data;
  if (found) {
    const value = v[found.list][found.index];
    if (value) setOpen({ list: found.list, value, mistakes: found.inside } as Open);
    setFound(null);
  }

  const edit = (list: ListName, index: number) => {
    const at = `${list}.${index}.`;
    const inside = Object.entries(form.errors).filter(([k]) => k.startsWith(at));
    const mistakes = inside.length ? Object.fromEntries(inside.map(([k, text]) => [k.slice(at.length), text])) : undefined;
    setOpen({ list, value: v[list][index], mistakes } as Open);
  };
  const put = (list: ListName, value: { id: string }) => {
    const index = v[list].findIndex((x) => x.id === value.id);
    const all = (items: { id: string }[]) => (index < 0 ? [...items, value] : items.map((x) => (x.id === value.id ? value : x)));
    form.update(list, all as never, `${list}.${index < 0 ? "new" : index}`);
    setOpen(null);
  };
  const remove = async (list: ListName, item: { id: string; label: Record<string, string> }) => {
    const known = form.base[list].some((x) => x.id === item.id);
    const question = { title: s.deleteTitle(nameOf(item.label) || s.nameless), text: s.deleteText };
    if (known && !(await ask({ ...question, action: t.common.delete, danger: true }))) return;
    // Those after it have other numbers now, so the whole list is looked at anew.
    form.update(list, (all) => (all as { id: string }[]).filter((x) => x.id !== item.id) as never);
  };
  /** What every list needs to know. */
  const common = <L extends ListName>(list: L) => ({
    at: list,
    errors: form.errors,
    items: v[list],
    onChange: (items: SellingDraft[L], at: string = list) => form.update(list, () => items as never, at),
    onEdit: (item: { id: string }) =>
      edit(
        list,
        v[list].findIndex((x) => x.id === item.id),
      ),
    onRemove: (item: { id: string; label: Record<string, string> }) => void remove(list, item),
  });

  const nameOfWay = (way: string) => {
    const one = [...v.shippings, ...v.payments].find((x) => x.id === way);
    return one && nameOf(one.label);
  };
  // A new one begins with the standard class. If classes may not be seen, those of the neighbours have to do.
  const taxClass = classes[0]?.id ?? v.shippings[0]?.tax_class ?? v.extras[0]?.tax_class;
  const aboutShipping = (m: ShippingDraft) => {
    const { tariff, when } = shippingOf(m, currencies);
    const parts = [tariffSummary(tariff, m.kind === "pickup", around), ...whenSummary(when, nameOfWay, around)];
    return parts.filter(Boolean).join("; ");
  };
  const aboutPayment = (m: PaymentDraft) => {
    const { when, hold_days } = paymentOf(m, currencies);
    const hold = hold_days && s.payments.holdShort(hold_days);
    const kind = s.payments.kinds[m.kind];
    // Most people call it just what it is.
    const how = m.kind === "module" ? providerOf(m, providers, lang).name : kind === nameOf(m.label) ? "" : kind;
    return [how, hold, ...whenSummary(when, nameOfWay, around)].filter(Boolean).join(", ");
  };
  const markPayment = (m: PaymentDraft) =>
    m.kind === "module" &&
    providerOf(m, providers, lang).broken && (
      <>
        {" "}
        <Badge tone="warn">{s.payments.broken}</Badge>
      </>
    );
  const aboutExtra = (m: ExtraDraft) => extraSummary(extraOf(m, currencies), nameOfWay, around);

  const dialog = () => {
    if (!open) return null;
    const { list, mistakes } = open;
    const shared = { mistakes, onClose: () => setOpen(null), onSave: (value: { id: string }) => put(list, value) };
    switch (open.list) {
      case "shippings":
        return <ShippingDialog {...shared} value={open.value} />;
      case "payments":
        return <PaymentDialog {...shared} value={open.value} shippings={v.shippings} />;
      case "extras":
        return <ExtraDialog {...shared} value={open.value} shippings={v.shippings} payments={v.payments} />;
    }
  };
  return (
    <ReadOnly value={!editable}>
      <Form form={form} action={t.common.save} page>
        <Methods
          {...common("shippings")}
          title={s.shippings.title}
          about={v.shippings.length ? s.shippings.about : s.shippings.emptyText}
          add={s.shippings.add}
          empty={s.shippings.empty}
          icon={Truck}
          summary={aboutShipping}
          onAdd={taxClass ? () => setOpen({ list: "shippings", value: newShipping(store.country, taxClass) }) : undefined}
        />
        <Methods
          {...common("payments")}
          title={s.payments.title}
          about={v.payments.length ? s.payments.about : s.payments.emptyText}
          add={s.payments.add}
          empty={s.payments.empty}
          icon={CreditCard}
          summary={aboutPayment}
          mark={markPayment}
          onAdd={() => setOpen({ list: "payments", value: newPayment() })}
        />
        <Methods
          {...common("extras")}
          title={s.extras.title}
          about={s.extras.about}
          add={s.extras.add}
          empty={s.extras.empty}
          summary={aboutExtra}
          onAdd={taxClass ? () => setOpen({ list: "extras", value: newExtra(taxClass) }) : undefined}
        />
        {!taxClass && editable && <FieldError>{s.noClasses}</FieldError>}
        <Checkout form={form} />
        <Abroad form={form} />
        <StaleNotice stale={stale} title={s.stale} label={(k) => named(t.codes.fields, k)} show={() => null} />
      </Form>
      {dialog()}
    </ReadOnly>
  );
}
