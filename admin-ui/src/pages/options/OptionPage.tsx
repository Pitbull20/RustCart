import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import * as api from "../../api/client.gen";
import { ApiError, isCode } from "../../api/http";
import { optionsQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import type { PageProps } from "../../app/sections";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { navigate } from "../../lib/router";
import { merge, mergeLists } from "../../lib/same";
import { Button } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { ask } from "../../ui/Dialog";
import { Form, Loaded, NotFound, PageHeader } from "../../ui/Page";
import { ReadOnly } from "../../ui/readOnly";
import { toast } from "../../ui/Toasts";
import { StaleNotice, useVersionedForm } from "../../ui/versioned";
import { HistoryLink } from "../audit/HistoryLink";
import { CatalogGate, useCatalog, useTextLanguage } from "../catalog/Catalog";
import { labelLanguage } from "../catalog/LabelField";
import { UsedBy, UsesLink } from "../catalog/UsedBy";
import { bodyOf, checkOption, readOption } from "./draft";
import { OptionFields } from "./OptionFields";

export default function OptionPage({ params }: PageProps) {
  const { t } = useI18n();
  const options = useQuery(optionsQuery);
  return (
    <CatalogGate title={t.catalog.options.title}>
      <Loaded query={options}>
        {(list) => {
          const option = list.find((o) => o.id === params.id);
          return option ? <OptionForm option={option} /> : <NotFound />;
        }}
      </Loaded>
    </CatalogGate>
  );
}

function OptionForm({ option }: { option: api.OptionType }) {
  const { t } = useI18n();
  const o = t.catalog.options;
  const queries = useQueryClient();
  const editable = useCan()("catalog.write");
  const { nameOf, languages, main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const { id } = option;
  const again = async (signal: AbortSignal) => {
    const now = (await api.listOptions(signal)).find((x) => x.id === id);
    if (!now) throw new ApiError(404, "not_found", "option not found");
    return now;
  };
  const { form, base, stale } = useVersionedForm({
    view: option,
    query: { queryKey: optionsQuery.queryKey, queryFn: ({ signal }) => again(signal) },
    keep: (next) => queries.setQueryData(optionsQuery.queryKey, (all) => all?.map((x) => (x.id === id ? next : x))),
    read: readOption,
    saved: o.saved,
    merge: (was, mine, theirs) => ({ ...merge(was, mine, theirs), values: mergeLists(was.values, mine.values, theirs.values) }),
    check: (v) => checkOption(v, main, t.codes.errors.required),
    failed: (fields) => setLang(labelLanguage(fields, lang)),
    save: (_, version, all) => api.updateOption({ id, body: { ...bodyOf(all, languages), version } }),
  });
  const name = nameOf(base.label);
  /** Values that are on the server and are not here any more. */
  const removed = () => {
    const left = new Set(form.values.values.map((v) => v.id));
    return form.base.values.flatMap(({ id, label }) => (id && !left.has(id) ? [{ id, name: nameOf(label) }] : []));
  };
  const remove = useAction(
    async () => {
      if (!(await ask({ title: o.deleteTitle(name), text: o.deleteText, action: t.common.delete, danger: true }))) return;
      await api.deleteOption({ id });
      toast({ kind: "ok", text: o.deleted });
      await navigate("/options", { force: true });
    },
    undefined,
    { inline: true },
  );
  return (
    <>
      <PageHeader title={name} back={{ to: "/options", label: o.title }}>
        <UsesLink id={id} count={option.products} />
        <HistoryLink kind="option" id={id} />
        {editable && (
          <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
            {t.common.delete}
          </Button>
        )}
      </PageHeader>
      <div className="stack">
        <Problem error={remove.problem}>{isCode(remove.problem, "option_in_use") && <UsedBy things={[{ id, name }]} />}</Problem>
        <ReadOnly value={!editable}>
          <Form form={form} action={t.common.save} page help={(e) => isCode(e, "value_in_use") && <UsedBy things={removed()} />}>
            <OptionFields {...{ form, lang, editable }} onLang={setLang} />
            <StaleNotice stale={stale} label={(k) => named(t.codes.fields, k)} show={() => null} />
          </Form>
        </ReadOnly>
      </div>
    </>
  );
}
