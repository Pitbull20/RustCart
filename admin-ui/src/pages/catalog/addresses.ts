// Addresses of the pages of a product or a category. In a form every language of the shop has a field, the server is
// sent only those that have been edited.

export const readAddresses = (given: Record<string, string>, languages: string[]): Record<string, string> =>
  Object.fromEntries(languages.map((l) => [l, given[l] ?? ""]));

/**
 * Only what has been touched: the address of a draft follows its name as long as nobody writes one, so an untouched
 * field must not look written. `null` asks for a new one out of the name.
 */
export function addressChanges(now: Record<string, string>, base: Record<string, string>): Record<string, string | null> {
  const touched = Object.entries(now).filter(([l, address]) => address !== base[l]);
  return Object.fromEntries(touched.map(([l, address]) => [l, address.trim() || null]));
}
