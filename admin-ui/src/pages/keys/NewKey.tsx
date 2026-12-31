import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { navigate, useUnsaved } from "../../lib/router";
import { CopyField } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { SelectField, TextField } from "../../ui/Field";
import { Card, Form, PageHeader } from "../../ui/Page";
import { PermissionPicker } from "../roles/PermissionPicker";

const DAY = 86_400_000;

export default function NewKey() {
  const { t } = useI18n();
  const [key, setKey] = useState("");
  const back = { to: "/api-keys", label: t.team.keys.title };
  if (key) return <Ready value={key} />;
  return (
    <>
      <PageHeader title={t.team.keys.create} intro={t.team.keys.createIntro} back={back} />
      <KeyForm onDone={(k) => setKey(k.key)} />
    </>
  );
}

function KeyForm({ onDone }: { onDone: (key: api.ApiKey) => void }) {
  const { t } = useI18n();
  const stores = useQuery({ ...storesQuery, enabled: useCan()("store.read") });
  const form = useForm({
    initial: { name: "", permissions: [] as string[], store_id: "", days: "365" },
    required: ["name"],
    check: (v): Record<string, string> => (v.permissions.length ? {} : { permissions: t.team.roles.noneChosen }),
    submit: ({ name, permissions, store_id, days }) => {
      const expires_at = days ? new Date(Date.now() + Number(days) * DAY).toISOString() : null;
      return api.createApiClient({ body: { name, permissions, store_id: store_id || null, expires_at } });
    },
    done: onDone,
  });
  return (
    <Card>
      <Form form={form} action={t.team.keys.create} always>
        <TextField label={t.team.keys.name} hint={t.team.keys.nameHint} autoComplete="off" {...form.field("name")} />
        <SelectField label={t.team.keys.where} {...form.field("store_id")}>
          <option value="">{t.common.everywhere}</option>
          {stores.data?.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </SelectField>
        <SelectField label={t.team.keys.term} {...form.field("days")}>
          {Object.entries(t.team.keys.terms).map(([days, name]) => (
            <option key={days} value={days}>
              {name}
            </option>
          ))}
        </SelectField>
        <h2>{t.team.keys.rights}</h2>
        <PermissionPicker {...form.field("permissions")} />
      </Form>
    </Card>
  );
}

function Ready({ value }: { value: string }) {
  const { t } = useI18n();
  useUnsaved(() => true);
  return (
    <>
      <PageHeader title={t.team.keys.readyTitle} />
      <Card>
        <div className="stack">
          <CopyField label={t.team.keys.key} value={value} />
          <Callout tone="warn">{t.team.keys.readyText}</Callout>
          <div>
            <Button onClick={() => void navigate("/api-keys", { force: true })}>{t.team.keys.copied}</Button>
          </div>
        </div>
      </Card>
    </>
  );
}
