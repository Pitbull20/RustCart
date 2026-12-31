import { Trash2 } from "lucide-react";
import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { useAction } from "../../lib/action";
import type { Form as FormState } from "../../lib/form";
import { Button } from "../../ui/Button";
import { Problem } from "../../ui/Callout";
import { ask, Dialog } from "../../ui/Dialog";
import { Form } from "../../ui/Page";
import { toast } from "../../ui/Toasts";
import { HistoryLink } from "../audit/HistoryLink";

interface Props {
  title: string;
  form: FormState;
  /** What is being changed; `null` for something new. */
  entry: { kind: string; id: string } | null;
  create: string;
  /** Absent for what cannot be deleted. */
  remove?: { run: () => Promise<unknown>; title: string; text: string; done: string };
  onClose: () => void;
  children: ReactNode;
}

/** A rate or a class of products: a few fields, and a way to delete it. */
export function EntryDialog({ title, form, entry, create, remove, onClose, children }: Props) {
  const { t } = useI18n();
  const deletion = useAction(
    async () => {
      if (!remove) return;
      if (!(await ask({ title: remove.title, text: remove.text, action: t.common.delete, danger: true }))) return;
      await remove.run();
      toast({ kind: "ok", text: remove.done });
      onClose();
    },
    undefined,
    { inline: true },
  );
  return (
    <Dialog title={title} onClose={onClose}>
      <Form
        form={form}
        action={entry ? t.common.save : create}
        always={!entry}
        extra={
          entry && (
            <>
              {remove && (
                <Button look="danger" icon={Trash2} busy={deletion.busy} onClick={() => deletion.start()}>
                  {t.common.delete}
                </Button>
              )}
              <HistoryLink kind={entry.kind} id={entry.id} />
            </>
          )
        }
      >
        {children}
        <Problem error={deletion.problem} />
      </Form>
    </Dialog>
  );
}
