import type { OptionInput, OptionType } from "../../api/client.gen";
import type { FieldErrors } from "../../lib/form";
import { checkLabels } from "../catalog/LabelField";
import { readValues, spoken, type ValueDraft } from "../catalog/values";

export interface OptionDraft {
  label: Record<string, string>;
  code: string;
  display: string;
  values: ValueDraft[];
}
export const EMPTY: OptionDraft = { label: {}, code: "", display: "buttons", values: [] };

export const readOption = ({ label, code, display, values }: OptionType): OptionDraft => ({
  label,
  code,
  display,
  values: readValues(values),
});
export const bodyOf = (o: OptionDraft, languages: string[]): OptionInput => ({
  label: spoken(o.label, languages),
  code: o.code.trim() || null,
  display: o.display,
  values: o.values.map(({ id, label, swatch, media_id }) => ({ id, label: spoken(label, languages), swatch, media_id })),
});
export const checkOption = (o: OptionDraft, main: string, required: string): FieldErrors => ({
  ...checkLabels("label", o.label, main, required),
  ...Object.assign({}, ...o.values.map((v, n) => checkLabels(`values.${n}.label`, v.label, main, required))),
});
