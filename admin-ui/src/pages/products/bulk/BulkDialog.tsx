import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { brandsQuery, storesQuery } from "../../../api/queries";
import { useCan } from "../../../app/access";
import { useI18n } from "../../../i18n";
import { type FormOf, useForm } from "../../../lib/form";
import { Button } from "../../../ui/Button";
import { Callout, Problem } from "../../../ui/Callout";
import { Combo } from "../../../ui/Combo";
import { Dialog, DialogActions } from "../../../ui/Dialog";
import { CheckField, FieldError, SelectField } from "../../../ui/Field";
import { Form } from "../../../ui/Page";
import { useCatalog } from "../../catalog/Catalog";
import { CategoryChoice } from "../../catalog/CategoryPicker";
import { useCategories } from "../../catalog/categories";
import { actionOf, type BulkDraft, checkBulk, KINDS, type Kind } from "./actions";
import { PriceFields, stepsOf } from "./PriceFields";
import { Result } from "./Result";
import { useBulk } from "./useBulk";

interface Props {
  ids: string[];
  titles: Map<string, string>;
  deleting: boolean;
  /** `gone`: these products do not exist any more. */
  onClose: (gone: boolean) => void;
}

/** What to do with the selected products, then the progress, then what has come out of it. */
export function BulkDialog({ ids, titles, deleting, onClose }: Props) {
  const { t } = useI18n();
  const b = t.products.bulk;
  const can = useCan();
  const { currencies } = useCatalog();
  const { run, start, stop } = useBulk();
  // As they were in the beginning: the list is read again after the work, and what is gone is not in it any more.
  const [known] = useState(titles);
  const currency = currencies[0];
  const initial: BulkDraft = {
    kind: "set_status",
    status: "active",
    brand: null,
    categories: [],
    stores: [],
    direction: "cheaper",
    percent: "",
    currency: currency?.code ?? "",
    step: stepsOf(currency?.exponent ?? 2)[0] ?? "1",
    crossOut: true,
  };
  const form = useForm({
    initial,
    guard: false,
    check: (d) => (deleting ? {} : checkBulk(d, t)),
    submit: (d) => start(ids, deleting ? { do: "delete" } : actionOf(d)),
  });
  const kinds = KINDS.filter(
    (k) => (k !== "change_prices" || can("price.write")) && (!k.endsWith("_stores") || can("store.read")),
  );
  if (run) {
    return (
      <Dialog
        title={deleting ? b.actions.delete : b.actions[form.values.kind]}
        closable={run.state !== "running"}
        onClose={() => onClose(deleting)}
      >
        <Result {...{ run, deleting, stop }} titles={known} onClose={() => onClose(deleting)} />
      </Dialog>
    );
  }
  if (deleting) {
    return (
      <Dialog alert title={b.deleteTitle(ids.length)} onClose={() => onClose(false)}>
        <p>{b.deleteText}</p>
        <Problem error={form.problem} />
        <DialogActions>
          <Button onClick={() => onClose(false)}>{t.common.cancel}</Button>
          <Button look="danger" onClick={() => void form.onSubmit()}>
            {b.deleteAction}
          </Button>
        </DialogActions>
      </Dialog>
    );
  }
  return (
    <Dialog title={b.title(ids.length)} onClose={() => onClose(false)}>
      <Form form={form} action={b.apply} always>
        <SelectField label={b.what} value={form.values.kind} onChange={(v) => form.set("kind", v as Kind)}>
          {kinds.map((k) => (
            <option key={k} value={k}>
              {b.actions[k]}
            </option>
          ))}
        </SelectField>
        <Details form={form} ids={ids} />
      </Form>
    </Dialog>
  );
}

const STATUSES = ["active", "draft", "archived"];

function Details({ form, ids }: { form: FormOf<BulkDraft>; ids: string[] }) {
  const { t } = useI18n();
  const { kind, status } = form.values;
  if (kind === "change_prices") return <PriceFields form={form} ids={ids} />;
  if (kind === "set_brand") return <Brand form={form} />;
  if (kind === "add_stores" || kind === "remove_stores") return <Stores form={form} />;
  if (kind === "add_categories" || kind === "remove_categories") return <CategoryList form={form} />;
  return (
    <SelectField label={t.products.page.status} hint={t.products.statusAbout[status]} {...form.field("status")}>
      {STATUSES.map((s) => (
        <option key={s} value={s}>
          {t.products.statuses[s]}
        </option>
      ))}
    </SelectField>
  );
}

function Brand({ form }: { form: FormOf<BulkDraft> }) {
  const { t } = useI18n();
  const brands = useQuery(brandsQuery).data ?? [];
  const none = { id: "", name: t.products.bulk.noBrand };
  return (
    <Combo
      label={t.products.page.brand}
      choices={[none, ...brands]}
      value={form.values.brand ?? none.id}
      onChange={(id) => form.set("brand", id || null)}
    />
  );
}

function Stores({ form }: { form: FormOf<BulkDraft> }) {
  const stores = useQuery(storesQuery).data ?? [];
  const { value, onChange, error } = form.field("stores");
  return (
    <div className="stack-s">
      {stores.map((s) => (
        <CheckField
          key={s.id}
          label={s.name}
          value={value.includes(s.id)}
          onChange={(on) => onChange(on ? [...value, s.id] : value.filter((id) => id !== s.id))}
        />
      ))}
      <FieldError>{error}</FieldError>
    </div>
  );
}

function CategoryList({ form }: { form: FormOf<BulkDraft> }) {
  const { categories } = useCategories();
  const { value, onChange, error } = form.field("categories");
  if (!categories) return null;
  return (
    <div className="stack">
      <CategoryChoice categories={categories} multiple chosen={value} onChange={onChange} />
      {error && (
        <Callout tone="bad">
          <FieldError>{error}</FieldError>
        </Callout>
      )}
    </div>
  );
}
