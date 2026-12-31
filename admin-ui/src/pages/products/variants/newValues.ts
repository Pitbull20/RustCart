import * as api from "../../../api/client.gen";
import { useCatalog } from "../../catalog/Catalog";
import { splitNames } from "../../catalog/values";

/** Making options and values without leaving the product. A value that is there already is simply found. */
export function useNewValues() {
  const { main_language: main } = useCatalog();
  return {
    option: async (name: string) => (await api.createOption({ body: { label: { [main]: name } } })).id,
    /** One after another: this is the order in which customers will see them. */
    async optionValues(id: string, text: string) {
      const ids: string[] = [];
      for (const label of splitNames(text)) ids.push((await api.addOptionValue({ id, body: { label } })).id);
      return ids;
    },
    /** One name as it is: a comma may be a part of it. */
    choice: async (id: string, label: string) => (await api.addAttributeChoice({ id, body: { label } })).id,
  };
}
