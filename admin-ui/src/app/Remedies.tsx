import { useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useState } from "react";
import * as api from "../api/client.gen";
import { onProblem } from "../api/http";
import { useI18n } from "../i18n";
import { useForm } from "../lib/form";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { PasswordField } from "../ui/Field";
import { Form, Loading } from "../ui/Page";
import { useMe } from "./access";

const TwoFactorSetup = lazy(() => import("../pages/profile/TwoFactorSetup"));

type Open = { kind: "password" | "mfa"; finish: (repeat: boolean) => void };

/** Dialogs that remove an obstacle in the way of a request. After them the very same request is sent again. */
export function Remedies() {
  const [open, setOpen] = useState<Open[]>([]);
  useEffect(() => {
    const show = (kind: Open["kind"]) => () =>
      new Promise<boolean>((resolve) => {
        const mine: Open = {
          kind,
          finish(repeat) {
            setOpen((all) => all.filter((x) => x !== mine));
            resolve(repeat);
          },
        };
        // Switching the second factor on may itself ask for the password, so there may be two at once.
        setOpen((all) => [...all, mine]);
      });
    const off = [onProblem("confirm_required", show("password")), onProblem("mfa_setup_required", show("mfa"))];
    return () => {
      for (const f of off) f();
    };
  }, []);
  return open.map((o) =>
    o.kind === "password" ? <PasswordDialog key={o.kind} finish={o.finish} /> : <MfaDialog key={o.kind} finish={o.finish} />,
  );
}

function PasswordDialog({ finish }: { finish: Open["finish"] }) {
  const { t } = useI18n();
  const me = useMe();
  const form = useForm({
    initial: { password: "" },
    required: ["password"],
    guard: false,
    submit: (body) => api.confirm({ body }),
    done: () => finish(true),
  });
  return (
    <Dialog title={t.auth.confirmTitle} onClose={() => finish(false)}>
      <Form
        form={form}
        action={t.auth.confirmAction}
        always
        extra={<Button onClick={() => finish(false)}>{t.common.cancel}</Button>}
      >
        <p>{t.auth.confirmText}</p>
        <input type="hidden" name="username" autoComplete="username" value={me.email ?? ""} />
        <PasswordField label={t.auth.password} autoComplete="current-password" {...form.field("password")} />
      </Form>
    </Dialog>
  );
}

function MfaDialog({ finish }: { finish: Open["finish"] }) {
  const { t } = useI18n();
  const queries = useQueryClient();
  const [closable, setClosable] = useState(true);
  return (
    <Dialog title={t.auth.mfaNeededTitle} closable={closable} onClose={() => finish(false)}>
      <Suspense fallback={<Loading />}>
        <TwoFactorSetup
          intro={t.auth.mfaNeededText}
          onCodes={() => setClosable(false)}
          onDone={() => {
            void queries.invalidateQueries();
            finish(true);
          }}
        />
      </Suspense>
    </Dialog>
  );
}
