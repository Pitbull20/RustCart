import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import * as api from "../../api/client.gen";
import { useMe } from "../../app/access";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { useUnsaved } from "../../lib/router";
import { Badge } from "../../ui/Bits";
import { Button } from "../../ui/Button";
import { ask } from "../../ui/Dialog";
import { PasswordField } from "../../ui/Field";
import { Card, Form, PageHeader } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import TwoFactorSetup from "./TwoFactorSetup";

export default function ProfilePage() {
  const { t } = useI18n();
  const me = useMe();
  return (
    <>
      <PageHeader title={t.profile.title} intro={`${me.name} · ${me.email}`} />
      <div className="stack">
        <TwoFactor />
        <Password />
      </div>
    </>
  );
}

function TwoFactor() {
  const { t } = useI18n();
  const me = useMe();
  const queries = useQueryClient();
  const [replacing, setReplacing] = useState(false);
  // While the codes are on the screen the server already says "on"; what is shown must not change under them.
  const [showingCodes, setShowingCodes] = useState(false);
  useUnsaved(() => showingCodes);
  const off = useAction(async () => {
    const { mfaTurnOffTitle: title, mfaTurnOffText: text, mfaTurnOff: action } = t.profile;
    if (!(await ask({ title, text, action, danger: true }))) return;
    await api.disableTotp();
    toast({ kind: "ok", text: t.profile.mfaTurnedOff });
  });
  const done = () => {
    setShowingCodes(false);
    setReplacing(false);
    void queries.invalidateQueries();
    toast({ kind: "ok", text: t.profile.mfaTurnedOn });
  };
  const setup = !me.mfa || replacing || showingCodes;
  return (
    <Card
      title={t.profile.mfaTitle}
      actions={<Badge tone={me.mfa ? "good" : "warn"}>{me.mfa ? t.profile.mfaOn : t.profile.mfaOff}</Badge>}
    >
      {setup ? (
        <TwoFactorSetup
          intro={me.mfa ? t.profile.mfaReplaceHint : t.profile.mfaAbout}
          start={me.mfa ? t.profile.mfaReplace : undefined}
          onCodes={() => setShowingCodes(true)}
          onDone={done}
        />
      ) : (
        <div className="stack">
          <p>{t.profile.mfaAbout}</p>
          <div className="row">
            <Button onClick={() => setReplacing(true)}>{t.profile.mfaReplace}</Button>
            <Button look="danger" busy={off.busy} onClick={() => off.start()}>
              {t.profile.mfaTurnOff}
            </Button>
          </div>
        </div>
      )}
    </Card>
  );
}

function Password() {
  const { t } = useI18n();
  const me = useMe();
  const form = useForm({
    initial: { old: "", new: "" },
    required: ["old", "new"],
    guard: false,
    submit: (body) => api.changePassword({ body }),
    // The server calls both of them "password".
    fieldOf: (e) => ({ bad_password: "old", weak_password: "new" })[e.code],
    done() {
      form.restart({ old: "", new: "" });
      toast({ kind: "ok", text: t.profile.passwordChanged });
    },
  });
  return (
    <Card title={t.profile.passwordTitle} about={t.profile.passwordAbout}>
      <Form form={form} action={t.profile.changePassword} always>
        <input type="hidden" name="username" autoComplete="username" value={me.email ?? ""} />
        <PasswordField label={t.profile.oldPassword} autoComplete="current-password" {...form.field("old")} />
        <PasswordField
          label={t.profile.newPassword}
          hint={t.auth.passwordHint}
          autoComplete="new-password"
          {...form.field("new")}
        />
      </Form>
    </Card>
  );
}
