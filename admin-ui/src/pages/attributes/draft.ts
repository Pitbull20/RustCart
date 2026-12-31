import type { Attribute, AttributeInput } from "../../api/client.gen";
import type { FieldErrors } from "../../lib/form";
import { checkLabels } from "../catalog/LabelField";
import { readValues, spoken, type ValueDraft } from "../catalog/values";

export const KINDS = ["enum", "number", "bool", "text", "date"];

export interface AttributeDraft {
  label: Record<string, string>;
  kind: string;
  unit: string;
  filterable: boolean;
  comparable: boolean;
  choices: ValueDraft[];
}
export const EMPTY: AttributeDraft = { label: {}, kind: "enum", unit: "", filterable: true, comparable: true, choices: [] };

export const readAttribute = ({ label, kind, unit, filterable, comparable, choices }: Attribute): AttributeDraft => ({
  label,
  kind,
  unit,
  filterable,
  comparable,
  choices: readValues(choices),
});
export const bodyOf = (a: AttributeDraft, languages: string[]): AttributeInput => ({
  kind: a.kind,
  label: spoken(a.label, languages),
  unit: a.kind === "number" ? a.unit : "",
  filterable: a.filterable,
  comparable: a.comparable,
  choices: a.kind === "enum" ? a.choices.map(({ id, label }) => ({ id, label: spoken(label, languages) })) : [],
});
export const checkAttribute = (a: AttributeDraft, main: string, required: string): FieldErrors => ({
  ...checkLabels("label", a.label, main, required),
  ...(a.kind === "enum"
    ? Object.assign({}, ...a.choices.map((v, n) => checkLabels(`choices.${n}.label`, v.label, main, required)))
    : {}),
});
