import { useQuery } from "@tanstack/react-query";
import { pagesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import type { FormOf } from "../../lib/form";
import { Link } from "../../lib/router";
import { Combo } from "../../ui/Combo";
import { SelectField, TextField } from "../../ui/Field";
import { Card } from "../../ui/Page";
import { exampleOf } from "./abroad";
import type { SellingDraft } from "./draft";
import css from "./selling.module.css";
import { useShop } from "./shop";

/** What is asked from a customer besides the delivery and the payment. */
export function Checkout({ form }: { form: FormOf<SellingDraft> }) {
  const { t } = useI18n();
  const s = t.selling.checkout;
  const { store, nameOf } = useShop();
  const mayRead = useCan()("content.read");
  const pages = useQuery({ ...pagesQuery, enabled: mayRead }).data ?? [];
  const chosen = form.values.terms_page;
  const page = pages.find((p) => p.id === chosen);
  const choices = pages
    .filter((p) => p.stores.includes(store.id) || p.id === chosen)
    .map((p) => ({ id: p.id, name: nameOf(p.titles), hint: p.status === "published" ? undefined : s.draft }));
  const about = !mayRead ? s.termsHidden : !chosen ? s.noTerms : page && page.status !== "published" ? s.termsDraft : s.termsHint;
  return (
    <Card title={s.title}>
      <div className="stack">
        <SelectField label={s.phone} {...form.field("ask_phone")}>
          {(["needed", "optional", "no"] as const).map((x) => (
            <option key={x} value={x}>
              {s.phones[x]}
            </option>
          ))}
        </SelectField>
        <Combo
          label={s.terms}
          hint={about}
          placeholder={t.common.choose}
          optional
          clearable
          choices={choices}
          // Without the right to see pages there is no name, but there is still something chosen.
          disabled={mayRead ? undefined : true}
          value={chosen}
          onChange={(id) => form.set("terms_page", id)}
          error={form.error("terms_page")}
        />
        <TextField
          label={s.prefix}
          hint={s.prefixHint(`${form.values.order_prefix.trim()}1024`)}
          optional
          autoComplete="off"
          spellCheck={false}
          {...form.field("order_prefix")}
        />
      </div>
    </Card>
  );
}

/** What happens to taxes in other countries. Words alone are hard to believe here, so there is an example. */
export function Abroad({ form }: { form: FormOf<SellingDraft> }) {
  const { t, f } = useI18n();
  const s = t.selling.abroad;
  const { store } = useShop();
  const v = form.values;
  const { unknown, other } = exampleOf(v.tax_abroad, v.price_abroad);
  const may = useCan()("setting.read");
  return (
    <Card title={s.title} about={s.about} actions={may && <Link to="/taxes">{s.toTaxes}</Link>}>
      <div className="stack">
        <div className={css.pair}>
          <SelectField label={s.tax} {...form.field("tax_abroad")}>
            {(["home", "none"] as const).map((x) => (
              <option key={x} value={x}>
                {s.taxes[x]}
              </option>
            ))}
          </SelectField>
          {store.show_prices_with_tax && (
            <SelectField label={s.price} {...form.field("price_abroad")}>
              {(["price", "net"] as const).map((x) => (
                <option key={x} value={x}>
                  {s.prices[x]}
                </option>
              ))}
            </SelectField>
          )}
        </div>
        {store.show_prices_with_tax ? (
          <div className={css.example}>
            <table>
              <caption>{s.example}</caption>
              <thead>
                <tr>
                  <td />
                  <th scope="col">{s.customer}</th>
                  <th scope="col">{s.ofTax}</th>
                  <th scope="col">{s.yours}</th>
                </tr>
              </thead>
              <tbody>
                {(
                  [
                    [s.unknown, unknown],
                    [s.other, other],
                  ] as const
                ).map(([name, x]) => (
                  <tr key={name}>
                    <th scope="row">{name}</th>
                    <td>{f.typed(x.pays)}</td>
                    <td>{f.typed(x.tax)}</td>
                    <td>{f.typed(x.left)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <p className="small soft">{s.withoutTax}</p>
        )}
      </div>
    </Card>
  );
}
