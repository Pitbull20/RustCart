import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import * as api from "../../api/client.gen";
import { ApiError, isCode } from "../../api/http";
import { attributesQuery } from "../../api/queries";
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
import { AttributeFields } from "./AttributeFields";
import { bodyOf, checkAttribute, readAttribute } from "./draft";

export default function AttributePage({ params }: PageProps) {
  const { t } = useI18n();
  const attributes = useQuery(attributesQuery);
  return (
    <CatalogGate title={t.catalog.attributes.title}>
      <Loaded query={attributes}>
        {(list) => {
          const attribute = list.find((a) => a.id === params.id);
          return attribute ? <AttributeForm attribute={attribute} /> : <NotFound />;
        }}
      </Loaded>
    </CatalogGate>
  );
}

function AttributeForm({ attribute }: { attribute: api.Attribute }) {
  const { t } = useI18n();
  const a = t.catalog.attributes;
  const queries = useQueryClient();
  const editable = useCan()("catalog.write");
  const { nameOf, languages, main_language: main } = useCatalog();
  const [lang, setLang] = useTextLanguage();
  const { id } = attribute;
  const { queryKey } = attributesQuery;
  const again = async (signal: AbortSignal) => {
    const now = (await api.listAttributes(signal)).find((x) => x.id === id);
    if (!now) throw new ApiError(404, "not_found", "attribute not found");
    return now;
  };
  const { form, base, stale } = useVersionedForm({
    view: attribute,
    query: { queryKey, queryFn: ({ signal }) => again(signal) },
    keep: (next) => queries.setQueryData(queryKey, (all) => all?.map((x) => (x.id === id ? next : x))),
    read: readAttribute,
    saved: a.saved,
    merge: (was, mine, theirs) => ({
      ...merge(was, mine, theirs),
      choices: mergeLists(was.choices, mine.choices, theirs.choices),
    }),
    check: (v) => checkAttribute(v, main, t.codes.errors.required),
    failed: (fields) => setLang(labelLanguage(fields, lang)),
    save: (_, version, all) => api.updateAttribute({ id, body: { ...bodyOf(all, languages), version } }),
  });
  const name = nameOf(base.label);
  /** Values that are on the server and are not here any more. */
  const removed = () => {
    const left = new Set(form.values.choices.map((v) => v.id));
    return form.base.choices.flatMap(({ id, label }) => (id && !left.has(id) ? [{ id, name: nameOf(label) }] : []));
  };
  const remove = useAction(
    async () => {
      if (!(await ask({ title: a.deleteTitle(name), text: a.deleteText, action: t.common.delete, danger: true }))) return;
      await api.deleteAttribute({ id });
      toast({ kind: "ok", text: a.deleted });
      await navigate("/attributes", { force: true });
    },
    undefined,
    { inline: true },
  );
  return (
    <>
      <PageHeader title={name} back={{ to: "/attributes", label: a.title }}>
        <UsesLink id={id} count={attribute.products} />
        <HistoryLink kind="attribute" id={id} />
        {editable && (
          <Button look="danger" icon={Trash2} busy={remove.busy} onClick={() => remove.start()}>
            {t.common.delete}
          </Button>
        )}
      </PageHeader>
      <div className="stack">
        <Problem error={remove.problem}>
          {isCode(remove.problem, "attribute_in_use") && <UsedBy things={[{ id, name }]} />}
        </Problem>
        <ReadOnly value={!editable}>
          <Form form={form} action={t.common.save} page help={(e) => isCode(e, "value_in_use") && <UsedBy things={removed()} />}>
            <AttributeFields {...{ form, lang, editable }} onLang={setLang} />
            <StaleNotice stale={stale} label={(k) => named(t.codes.fields, k)} show={() => null} />
          </Form>
        </ReadOnly>
      </div>
    </>
  );
}
