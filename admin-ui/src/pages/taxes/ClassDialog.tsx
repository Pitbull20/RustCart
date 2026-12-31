import * as api from "../../api/client.gen";
import { useI18n } from "../../i18n";
import { useForm } from "../../lib/form";
import { TextField } from "../../ui/Field";
import { toast } from "../../ui/Toasts";
import { EntryDialog } from "./EntryDialog";

interface Props {
  /** `null` for a new one. */
  entry: api.TaxClass | null;
  /** New products get the standard class, so it cannot be deleted. */
  standard: boolean;
  onClose: () => void;
}

export function ClassDialog({ entry, standard, onClose }: Props) {
  const { t } = useI18n();
  const x = t.shop.taxes;
  const form = useForm({
    initial: { name: entry?.name ?? "" },
    required: ["name"],
    async submit(body) {
      if (entry) await api.updateClass({ id: entry.id, body });
      else await api.createClass({ body });
    },
    done() {
      toast({ kind: "ok", text: entry ? x.classSaved : x.classCreated });
      onClose();
    },
  });
  return (
    <EntryDialog
      title={entry ? x.editClass(entry.name) : x.addClass}
      form={form}
      entry={entry && { kind: "tax_class", id: entry.id }}
      create={x.addClass}
      remove={
        entry && !standard
          ? {
              run: () => api.deleteClass({ id: entry.id }),
              title: x.deleteClassTitle(entry.name),
              text: x.deleteClassText,
              done: x.classDeleted,
            }
          : undefined
      }
      onClose={onClose}
    >
      <TextField label={x.name} hint={standard ? x.standardHint : undefined} autoComplete="off" {...form.field("name")} />
    </EntryDialog>
  );
}
