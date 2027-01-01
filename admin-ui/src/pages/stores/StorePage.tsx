import { useQuery } from "@tanstack/react-query";
import { ArrowUpToLine, Plus, X } from "lucide-react";
import * as api from "../../api/client.gen";
import { Cancelled } from "../../api/http";
import { storesQuery } from "../../api/queries";
import { useCanSomewhere } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { changed } from "../../lib/same";
import { Facts, Tag } from "../../ui/Bits";
import { Button, IconButton } from "../../ui/Button";
import { Chips, type Choice, Combo } from "../../ui/Combo";
import { ask } from "../../ui/Dialog";
import { CheckField, FieldError, SelectField, TextField } from "../../ui/Field";
import { Card, Form, Loaded, NotFound, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { HistoryLink } from "../audit/HistoryLink";
import { StoreAnchor } from "../catalog/OpenInStore";
import { canOpen, storeLink } from "../catalog/storeLink";
import { CountryField } from "./CountryField";
import { useKnown } from "./known";
import { StoreStatus } from "./StoreList";
import css from "./StorePage.module.css";
import { TimezoneField } from "./TimezoneField";

const STATUSES = ["draft", "live", "maintenance", "closed"] as const;

export default function StorePage({ params }: PageProps) {
  const { t } = useI18n();
  const stores = useQuery(storesQuery);
  return (
    <Loaded query={stores}>
      {(list) => {
        const store = list.find((s) => s.id === params.id);
        if (!store) return <NotFound />;
        return (
          <>
            <PageHeader title={store.name} back={{ to: "/stores", label: t.shop.stores.title }}>
              <StoreStatus status={store.status} />
              {canOpen(store, list) && <StoreAnchor href={storeLink(store, store.default_locale, "", location)} />}
              <HistoryLink kind="store" id={store.id} />
            </PageHeader>
            <StoreForm store={store} />
          </>
        );
      }}
    </Loaded>
  );
}

function StoreForm({ store }: { store: api.StoreView }) {
  const { t, f } = useI18n();
  const editable = useCanSomewhere("store.write");
  const { name, status, timezone, country = null, show_prices_with_tax, tax_rounding, domains, locales, currencies } = store;
  const known = useKnown();
  const form = useForm({
    initial: { name, status, timezone, country, show_prices_with_tax, tax_rounding, domains, locales, currencies },
    required: ["name"],
    async submit(v, base) {
      const closing = base.status === "live" && v.status !== "live";
      const question = {
        title: t.shop.stores.closeTitle(base.name),
        text: t.shop.stores.closeText,
        action: t.shop.stores.closeAction,
      };
      if (closing && !(await ask({ ...question, danger: true }))) throw new Cancelled();
      await api.updateStore({ id: store.id, body: changed({ ...v, domains: v.domains.filter((d) => d.trim()) }, base) });
    },
    done: () => toast({ kind: "ok", text: t.shop.stores.saved }),
  });
  return (
    <div className="stack">
      <Card>
        <fieldset disabled={!editable}>
          <Form form={form} action={t.common.save}>
            <TextField label={t.shop.stores.name} hint={t.shop.stores.nameHint} autoComplete="off" {...form.field("name")} />
            <SelectField
              label={t.shop.stores.status}
              hint={t.shop.stores.statusAbout[form.values.status]}
              {...form.field("status")}
            >
              {STATUSES.map((s) => (
                <option key={s} value={s}>
                  {t.shop.stores.statuses[s]}
                </option>
              ))}
            </SelectField>
            <TimezoneField {...form.field("timezone")} />
            <CountryField {...form.field("country")} />
            <CheckField label={t.shop.stores.withTax} hint={t.shop.stores.withTaxHint} {...form.field("show_prices_with_tax")} />
            <SelectField label={t.shop.stores.taxRounding} hint={t.shop.stores.taxRoundingHint} {...form.field("tax_rounding")}>
              {(["line", "document"] as const).map((by) => (
                <option key={by} value={by}>
                  {t.shop.stores.taxRoundings[by]}
                </option>
              ))}
            </SelectField>
            <Domains {...form.field("domains")} />
            <ManyOf
              label={t.shop.stores.languages}
              hint={t.shop.stores.languagesHint}
              adding={t.shop.stores.addLanguage}
              known={known.languages}
              nameOf={f.language}
              {...form.field("locales")}
            />
            <ManyOf
              label={t.shop.stores.currencies}
              hint={t.shop.stores.currenciesHint}
              adding={t.shop.stores.addCurrency}
              known={known.currencies}
              nameOf={(c) => `${c} — ${f.currency(c)}`}
              {...form.field("currencies")}
            />
          </Form>
        </fieldset>
      </Card>
      <Card>
        <div className="stack">
          <Facts
            rows={[
              [t.shop.stores.code, <Tag key="code">{store.code}</Tag>],
              [t.shop.stores.language, f.language(store.default_locale)],
              [t.shop.stores.currency, `${store.default_currency} — ${f.currency(store.default_currency)}`],
            ]}
          />
          <p className="small soft">{t.shop.stores.fixedHint}</p>
        </div>
      </Card>
    </div>
  );
}

interface ManyProps {
  label: string;
  hint: string;
  adding: string;
  known: Choice[];
  /** For what the server has and the browser has never heard of. */
  nameOf: (id: string) => string;
  /** The first one is the main, and it stays. */
  value: string[];
  onChange: (value: string[]) => void;
  error?: string;
}
function ManyOf({ label, hint, adding, known, nameOf, value, onChange, error }: ManyProps) {
  const { t } = useI18n();
  const [main] = value;
  return (
    <fieldset className="stack-s">
      <legend className="strong">{label}</legend>
      <p className="small soft">{hint}</p>
      <Chips
        label={label}
        items={value.map((id) => ({ id, name: nameOf(id) }))}
        onRemove={(id) => onChange(value.filter((x) => x !== id))}
        fixed={(id) => id === main}
      >
        {({ id }) => id === main && <span className="small soft">{t.shop.stores.main}</span>}
      </Chips>
      <Combo
        label={adding}
        hideLabel
        placeholder={adding}
        error={error}
        choices={known.filter((k) => !value.includes(k.id))}
        value={null}
        onChange={(id) => id && onChange([...value, id])}
      />
    </fieldset>
  );
}

function Domains({ value, onChange, error }: { value: string[]; onChange: (v: string[]) => void; error?: string }) {
  const { t } = useI18n();
  return (
    <fieldset className="stack">
      <legend className="strong">{t.shop.stores.domains}</legend>
      <p className="small soft">{t.shop.stores.domainsHint}</p>
      {value.map((d, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: the lines have no identity besides their place
        <div key={i} className={css.domain}>
          <TextField
            label={t.shop.stores.domain(i)}
            value={d}
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
            onChange={(v) => onChange(value.map((x, j) => (j === i ? v : x)))}
          />
          <IconButton label={t.shop.stores.removeDomain(d)} icon={X} onClick={() => onChange(value.filter((_, j) => j !== i))} />
          {i > 0 && (
            <IconButton
              label={t.shop.stores.makeMain}
              icon={ArrowUpToLine}
              onClick={() => onChange([d, ...value.filter((_, j) => j !== i)])}
            />
          )}
        </div>
      ))}
      <FieldError>{error}</FieldError>
      <div>
        <Button icon={Plus} onClick={() => onChange([...value, ""])}>
          {t.shop.stores.addDomain}
        </Button>
      </div>
    </fieldset>
  );
}
