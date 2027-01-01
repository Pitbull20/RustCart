import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Download, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { promotionQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { navigate } from "../../lib/router";
import { Button } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { ask } from "../../ui/Dialog";
import { TextField } from "../../ui/Field";
import { Form, Loaded, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { labelLanguage } from "../catalog/LabelField";
import { checkPromotion, inputOf, readPromotion } from "./draft";
import { PromotionFields } from "./PromotionFields";

export default function PromotionPage({ params }: PageProps) {
  const { t } = useI18n();
  const promotion = useQuery(promotionQuery(params.id ?? ""));
  return (
    <CatalogGate title={t.sales.promotions.title}>
      <Loaded query={promotion}>{(p) => <PromotionForm promotion={p} />}</Loaded>
    </CatalogGate>
  );
}

function PromotionForm({ promotion }: { promotion: api.Promotion }) {
  const { t, f } = useI18n();
  const p = t.sales.promotions;
  const { id } = promotion;
  const editable = useCan()("promotion.write");
  const { main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const { queryKey } = promotionQuery(id);
  const { form, base, stale } = useVersionedForm({
    view: promotion,
    query: { queryKey, queryFn: ({ signal }) => api.getPromotion({ id }, signal) },
    read: (x) => readPromotion(x, f.typed),
    saved: p.saved,
    check: (v) => checkPromotion(v, main, t.codes.errors),
    failed: (fields) => setLang(labelLanguage(fields, lang)),
    save: (_, version, all) => api.updatePromotion({ id, body: { version, promotion: inputOf(all) } }),
  });
  const remove = useAction(async () => {
    if (!(await ask({ title: p.deleteTitle(base.name ?? ""), text: p.deleteText, action: t.common.delete, danger: true })))
      return;
    await api.deletePromotion({ id });
    toast({ kind: "ok", text: p.deleted });
    await navigate("/promotions", { force: true });
  });
  return (
    <>
      <PageHeader title={base.name ?? ""} back={{ to: "/promotions", label: p.title }}>
        <HistoryLink kind="promotion" id={id} />
        {editable && (
          <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
            {t.common.delete}
          </Button>
        )}
      </PageHeader>
      <ReadOnly value={!editable}>
        <Form form={form} action={t.common.save} page>
          <PromotionFields
            {...{ form, lang }}
            onLang={setLang}
            // Codes are made without touching the form, so they come from what has been read last.
            codes={base.code ? <ManyCodes promotion={promotion} editable={editable} /> : undefined}
          />
          <StaleNotice
            stale={stale}
            title={p.stale}
            label={(k) => named(t.codes.fields, k)}
            show={(_, v) => (typeof v === "string" || typeof v === "number" ? String(v) || t.common.none : null)}
          />
        </Form>
      </ReadOnly>
    </>
  );
}

/** A thousand codes, each for one order. */
function ManyCodes({ promotion, editable }: { promotion: api.Promotion; editable: boolean }) {
  const { t, f } = useI18n();
  const p = t.sales.promotions;
  const queries = useQueryClient();
  const { id, more_codes: more } = promotion;
  const [count, setCount] = useState("100");
  const [prefix, setPrefix] = useState("");
  const make = useAction(
    () => api.makeCodes({ id, body: { count: Number(count) || 0, prefix } }),
    (made) => {
      toast({ kind: "ok", text: p.made(made.length) });
      void queries.invalidateQueries({ queryKey: promotionQuery(id).queryKey });
    },
    { inline: true },
  );
  const save = useAction(async () => {
    const all = await api.listCodes({ id });
    const file = new Blob([all.map((c) => c.code).join("\n")], { type: "text/plain" });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(file);
    link.download = "codes.txt";
    link.click();
    URL.revokeObjectURL(link.href);
  });
  return (
    <fieldset className="stack-s">
      <legend className="strong">{p.manyCodes}</legend>
      <p className="small soft">{p.manyAbout}</p>
      {editable && (
        <div className="row">
          <TextField label={p.howMany} inputMode="numeric" autoComplete="off" value={count} onChange={setCount} />
          <TextField label={p.prefix} optional autoComplete="off" value={prefix} onChange={setPrefix} />
        </div>
      )}
      <Problem error={make.problem} />
      <div className="row">
        {editable && (
          <Button icon={Plus} busy={make.busy} onClick={() => make.start()}>
            {p.make}
          </Button>
        )}
        {more > 0 && (
          <Button look="quiet" icon={Download} busy={save.busy} onClick={() => save.start()}>
            {p.download} ({f.number(more + 1)})
          </Button>
        )}
      </div>
    </fieldset>
  );
}
