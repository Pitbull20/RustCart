import { useQuery } from "@tanstack/react-query";
import { KeyRound, Plus } from "lucide-react";
import * as api from "../../api/client.gen";
import { apiClientsQuery, storesQuery } from "../../api/queries";
import { useCan } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { named } from "../../lib/describe";
import { Ago, Badge, Tag } from "../../ui/Bits";
import { Button, LinkButton } from "../../ui/Button";
import { Callout } from "../../ui/Callout";
import { ask } from "../../ui/Dialog";
import { Card, Empty, Loaded, PageHeader } from "../../ui/Page";
import { type Column, Table } from "../../ui/Table";
import { toast } from "../../ui/Toasts";

function stateOf(k: api.ApiClientView): "active" | "expired" | "revoked" {
  if (k.revoked_at) return "revoked";
  return k.expires_at && new Date(k.expires_at) < new Date() ? "expired" : "active";
}

export default function KeyList() {
  const { t, f } = useI18n();
  const can = useCan();
  const keys = useQuery(apiClientsQuery);
  const stores = useQuery({ ...storesQuery, enabled: can("store.read") });
  const columns: Column<api.ApiClientView>[] = [
    {
      head: t.team.keys.name,
      cell: (k) => (
        <>
          <span className="strong">{k.name}</span>
          <div>
            <Tag>rck_{k.key_prefix}_…</Tag>
          </div>
          {k.created_by && <p className="small soft">{t.team.keys.createdBy(k.created_by)}</p>}
          {k.creator_left && stateOf(k) === "active" && <Callout tone="warn">{t.team.keys.creatorLeft}</Callout>}
        </>
      ),
    },
    {
      head: t.team.keys.rights,
      cell: (k) => (
        <details>
          <summary>{t.team.roles.rightCount(k.permissions.length)}</summary>
          <ul className="small">
            {k.permissions.map((p) => (
              <li key={p}>{named(t.codes.permissions, p)}</li>
            ))}
          </ul>
        </details>
      ),
    },
    {
      head: t.team.keys.where,
      cell: (k) =>
        k.store_id ? (stores.data?.find((s) => s.id === k.store_id)?.name ?? t.common.unknownStore) : t.common.everywhere,
    },
    { head: t.team.keys.lastUsed, cell: (k) => (k.last_used_at ? <Ago at={k.last_used_at} /> : t.common.never) },
    { head: t.team.keys.expires, cell: (k) => (k.expires_at ? f.date(k.expires_at) : t.team.keys.forever) },
    {
      head: t.team.staff.status,
      cell: (k) => {
        const state = stateOf(k);
        return <Badge tone={state === "active" ? "good" : "neutral"}>{t.team.keys.states[state]}</Badge>;
      },
    },
    {
      head: t.common.actions,
      actions: true,
      cell: (k) => stateOf(k) !== "revoked" && can("api_client.write") && <Revoke client={k} />,
    },
  ];
  return (
    <>
      <PageHeader title={t.team.keys.title} intro={t.team.keys.intro}>
        {can("api_client.write") && (
          <LinkButton look="main" icon={Plus} to="/api-keys/new">
            {t.team.keys.create}
          </LinkButton>
        )}
      </PageHeader>
      <Card bare>
        <Loaded query={keys}>
          {(list) =>
            list.length ? (
              <Table label={t.team.keys.title} rows={list} rowKey={(k) => k.id} columns={columns} />
            ) : (
              <Empty icon={KeyRound} title={t.team.keys.empty}>
                {t.team.keys.emptyText}
              </Empty>
            )
          }
        </Loaded>
      </Card>
    </>
  );
}

function Revoke({ client }: { client: api.ApiClientView }) {
  const { t } = useI18n();
  const revoke = useAction(async () => {
    const question = { title: t.team.keys.revokeTitle(client.name), text: t.team.keys.revokeText, action: t.team.keys.revoke };
    if (!(await ask({ ...question, danger: true }))) return;
    await api.revokeApiClient({ id: client.id });
    toast({ kind: "ok", text: t.team.keys.revoked });
  });
  return (
    <Button look="danger" busy={revoke.busy} onClick={() => revoke.start()}>
      {t.team.keys.revoke}
      <span className="sr-only"> {client.name}</span>
    </Button>
  );
}
