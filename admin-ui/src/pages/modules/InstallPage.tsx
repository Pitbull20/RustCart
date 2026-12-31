import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import * as api from "../../api/client.gen";
import { localized, useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { navigate } from "../../lib/router";
import { Tag } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { Callout, Problem } from "../../ui/Callout";
import { CheckField } from "../../ui/Field";
import { Card, Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import css from "./InstallPage.module.css";
import type { Manifest } from "./manifest";
import { problemText } from "./manifest";
import { PermissionList } from "./PermissionList";
import { propertiesOf, type Schema } from "./schema";

interface Checked {
  file: File;
  about: api.Inspection;
}

/** Two steps: first only look what is inside and what it asks for, then install with the consent. */
export default function InstallPage() {
  const { t } = useI18n();
  const [checked, setChecked] = useState<Checked | null>(null);
  const back = { to: "/modules", label: t.modules.title };
  if (checked) return <Consent key={checked.file.name} {...checked} onOther={() => setChecked(null)} back={back} />;
  return (
    <>
      <PageHeader title={t.modules.file.title} intro={t.modules.file.intro} back={back} />
      <Choose onChecked={setChecked} />
    </>
  );
}

function Choose({ onChecked }: { onChecked: (c: Checked) => void }) {
  const { t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const inspect = useAction(
    async (file: File | undefined) => file && { file, about: await api.inspectModule({ body: { file } }) },
    (checked) => checked && onChecked(checked),
    { inline: true },
  );
  return (
    <div className="stack">
      {/* biome-ignore lint/a11y/noStaticElementInteractions: dragging is an extra for the mouse, the button below does the same */}
      <div
        className={`${css.drop} ${over ? css.over : ""}`}
        onDragOver={(e) => {
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false);
        }}
        onDrop={(e) => {
          e.preventDefault();
          setOver(false);
          inspect.start(e.dataTransfer.files[0]);
        }}
      >
        <span>{inspect.busy ? t.modules.file.checking : t.modules.file.drop}</span>
        <Button look="main" busy={inspect.busy} onClick={() => input.current?.click()}>
          {t.modules.file.pick}
        </Button>
        <input
          ref={input}
          type="file"
          accept=".rcm"
          aria-label={t.modules.file.label}
          hidden
          onChange={(e) => {
            inspect.start(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      <Problem error={inspect.problem} />
    </div>
  );
}

function Consent({ file, about, onOther, back }: Checked & { onOther: () => void; back: { to: string; label: string } }) {
  const { t, lang } = useI18n();
  const c = t.modules.consent;
  const queries = useQueryClient();
  const manifest = about.manifest as unknown as Manifest;
  const name = localized(manifest.name, lang) ?? manifest.id;
  const old = about.installed_version;
  const fresh = about.asks.filter((a) => !a.granted).length;
  const form = useForm({
    initial: { unsigned: false },
    guard: false,
    check: (v): Record<string, string> => (about.signed || v.unsigned ? {} : { unsigned: c.unsignedNeeded }),
    submit: ({ unsigned }) =>
      api.installModule({ body: { file, accept: about.asks.map((a) => a.key).join(","), allow_unsigned: String(unsigned) } }),
    async done(module) {
      await queries.invalidateQueries();
      // Some modules say that they are ready even with empty settings, so a new one is shown together with them.
      const settings =
        propertiesOf((module.settings_schema ?? {}) as Schema).length > 0 && (!old || module.state === "installed");
      await navigate(settings ? `/modules/${module.id}/settings` : `/modules/${module.id}`);
      toast({ kind: "ok", text: old ? c.doneUpdate : c.done });
    },
  });
  const other = (
    <Button look="quiet" onClick={onOther}>
      {t.modules.file.other}
    </Button>
  );
  return (
    <>
      <PageHeader
        title={old ? c.updateTitle(name) : c.newTitle(name)}
        back={back}
        intro={
          <span className="row">
            <Tag>{manifest.id}</Tag>
            {old ? c.fromTo(old, manifest.version) : `${t.modules.version} ${manifest.version}`}
          </span>
        }
      />
      <div className="stack">
        {manifest.description && <p>{localized(manifest.description, lang)}</p>}
        <Provides manifest={manifest} />
        {about.problems.length > 0 ? (
          <Card>
            <div className="stack">
              <Callout tone="bad" title={c.problems}>
                <ul>
                  {about.problems.map((p) => (
                    <li key={p.code}>{problemText(p, about.installed_version, t)}</li>
                  ))}
                </ul>
              </Callout>
              <div>{other}</div>
            </div>
          </Card>
        ) : (
          <Card title={c.asks} about={old && fresh > 0 ? c.freshCount(fresh) : undefined}>
            <Form form={form} action={old ? c.agreeUpdate : c.agree} always extra={other}>
              <PermissionList asks={about.asks} updating={old != null} />
              {about.signed ? (
                <Callout tone="good">{c.signedText}</Callout>
              ) : (
                <Callout tone="warn">
                  <p>{c.unsignedText}</p>
                  <CheckField label={c.unsignedAgree} {...form.field("unsigned")} />
                </Callout>
              )}
              {form.busy && <p role="status">{c.working}</p>}
            </Form>
          </Card>
        )}
      </div>
    </>
  );
}

export function Provides({ manifest }: { manifest: Manifest }) {
  const { t } = useI18n();
  const abilities = Object.keys(manifest.provides ?? {});
  if (!abilities.length) return null;
  return (
    <Card title={t.modules.provides}>
      <ul>
        {abilities.map((p) => (
          <li key={p}>{t.modules.capabilities[p] ?? p}</li>
        ))}
      </ul>
    </Card>
  );
}
