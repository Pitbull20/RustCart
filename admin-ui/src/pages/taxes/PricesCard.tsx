import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { changed } from "../../lib/same";
import { CheckField } from "../../ui/Field";
import { Card, Form } from "../../ui/Page";
import { toast } from "../../ui/Toasts";

/** Whether the amounts in the catalogue are written with the tax inside, for each currency. */
export function PricesCard({ prices }: { prices: api.BaseCurrency[] }) {
  const { t } = useI18n();
  const x = t.shop.taxes;
  const form = useForm({
    initial: Object.fromEntries(prices.map((p) => [p.code, p.prices_include_tax])),
    async submit(v, base) {
      for (const [currency, include_tax] of Object.entries(changed(v, base))) {
        await api.setPrices({ body: { currency, include_tax: !!include_tax } });
      }
    },
    done: () => toast({ kind: "ok", text: x.pricesSaved }),
  });
  return (
    <Card title={x.prices} about={x.pricesAbout}>
      <Form form={form} action={t.common.save}>
        {prices.map((p) => (
          <CheckField key={p.code} label={x.withTax(p.code)} {...form.field(p.code)} value={form.values[p.code] ?? false} />
        ))}
        <p className="small soft">{x.pricesHint}</p>
      </Form>
    </Card>
  );
}
