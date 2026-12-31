import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { Callout } from "../../ui/Callout";
import { PasswordField, TextField } from "../../ui/Field";
import { Form, PageHeader } from "../../ui/Page";
import { AuthLayout } from "./AuthLayout";

export function SignInPage({ onDone, sessionEnded }: { onDone: () => Promise<void>; sessionEnded: boolean }) {
  const { t } = useI18n();
  const form = useForm({
    initial: { email: "", password: "" },
    required: ["email", "password"],
    guard: false,
    async submit(body) {
      await api.signIn({ body });
      await onDone();
    },
  });
  return (
    <AuthLayout>
      <PageHeader title={t.auth.signInTitle} />
      {sessionEnded && <Callout tone="info">{t.auth.sessionEnded}</Callout>}
      <Form form={form} action={t.auth.signIn} always>
        <TextField type="email" label={t.auth.email} autoComplete="username" spellCheck={false} {...form.field("email")} />
        <PasswordField label={t.auth.password} autoComplete="current-password" {...form.field("password")} />
      </Form>
      <p className="soft small">{t.auth.forgot}</p>
    </AuthLayout>
  );
}
