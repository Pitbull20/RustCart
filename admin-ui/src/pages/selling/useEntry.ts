import { useState } from "react";
import { useI18n } from "../../i18n";
import { type FieldErrors, useForm } from "../../lib/form";
import { ask } from "../../ui/Dialog";
import { languageOf } from "./Fields";
import { useShop } from "./shop";

export interface EntryProps<D> {
  value: D;
  /** What the server has found in it. */
  mistakes?: FieldErrors;
  onSave: (value: D) => void;
  onClose: () => void;
}
interface Options<D> extends EntryProps<D> {
  check: (value: D) => FieldErrors;
  /** As it would come back from the server: without what has been typed and then hidden. */
  clean: (value: D) => D;
}
/** A dialog about one line of the page. Nothing goes to the server: the page is saved as a whole. */
export function useEntry<D extends object>({ value, mistakes, onSave, onClose, check, clean }: Options<D>) {
  const { t } = useI18n();
  const { languages } = useShop();
  const [lang, setLang] = useState(() => languageOf(mistakes ?? {}, languages[0] ?? ""));
  const form = useForm<D, D>({
    initial: value,
    mistakes,
    check,
    failed: (fields) => setLang((now) => languageOf(fields, now)),
    submit: async (v) => clean(v),
    done: onSave,
  });
  const close = async () => {
    const { unsavedTitle: title, leave: action, stay: cancel } = t.common;
    if (!form.dirty || (await ask({ title, text: t.selling.closeText, action, cancel, danger: true }))) onClose();
  };
  return { form, lang, setLang, close: () => void close() };
}
