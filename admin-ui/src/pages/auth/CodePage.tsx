import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import { useForm } from "../../lib/form";
import { Button } from "../../ui/Button";
import { Form, PageHeader } from "../../ui/Page";
import { AuthLayout } from "./AuthLayout";
import { CodeField, cleanCode } from "./CodeField";

export function CodePage({ onDone, onOther }: { onDone: () => Promise<void>; onOther: () => void }) {
  const { t } = useI18n();
  const form = useForm({
    initial: { code: "" },
    required: ["code"],
    guard: false,
    async submit({ code }) {
      await api.enterCode({ body: { code: cleanCode(code) } });
      await onDone();
    },
  });
  const other = useAction(() => api.signOut(), onOther);
  return (
    <AuthLayout>
      <PageHeader title={t.auth.codeTitle} intro={t.auth.codeText} />
      <Form
        form={form}
        action={t.auth.enter}
        always
        extra={
          <Button look="quiet" busy={other.busy} onClick={() => other.start()}>
            {t.auth.otherAccount}
          </Button>
        }
      >
        <CodeField {...form.field("code")} />
      </Form>
    </AuthLayout>
  );
}
