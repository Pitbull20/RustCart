import { useI18n } from "../i18n";
import { useForm } from "../lib/form";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { Form } from "../ui/Page";
import { addressOf } from "./commands";

interface LinkProps {
  href: string;
  onDone: (href: string | null) => void;
  onClose: () => void;
}
export function LinkDialog({ href, onDone, onClose }: LinkProps) {
  const { t } = useI18n();
  const e = t.controls.editor;
  const form = useForm({
    initial: { href },
    required: ["href"],
    guard: false,
    check: (v): Record<string, string> => (addressOf(v.href) ? {} : { href: e.linkBad }),
    submit: async (v) => addressOf(v.href),
    done: onDone,
  });
  return (
    <Dialog title={e.linkTitle} onClose={onClose}>
      <Form
        form={form}
        action={t.common.done}
        always
        extra={href && <Button onClick={() => onDone(null)}>{e.linkRemove}</Button>}
      >
        <TextField label={e.linkAddress} hint={e.linkHint} inputMode="url" autoComplete="off" {...form.field("href")} />
      </Form>
    </Dialog>
  );
}

interface AltProps {
  alt: string;
  onDone: (alt: string) => void;
  onClose: () => void;
}
export function AltDialog({ alt, onDone, onClose }: AltProps) {
  const { t } = useI18n();
  const e = t.controls.editor;
  const form = useForm({ initial: { alt }, guard: false, submit: async (v) => v.alt.trim(), done: onDone });
  return (
    <Dialog title={e.imageEdit} onClose={onClose}>
      <Form form={form} action={t.common.done} always>
        <TextField label={e.imageAlt} hint={e.imageAltHint} autoComplete="off" {...form.field("alt")} />
      </Form>
    </Dialog>
  );
}
