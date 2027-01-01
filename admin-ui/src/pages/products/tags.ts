/** `" Для  дому "` → `"Для дому"`, the same way as the server does it. */
const plain = (tag: string) => tag.trim().split(/\s+/).join(" ");
/** Several at once if they are divided by commas; what is there already is not repeated. */
export function addTags(tags: string[], typed: string): string[] {
  const out = [...tags];
  for (const tag of typed.split(",").map(plain)) {
    if (tag && !out.some((x) => x.toLocaleLowerCase() === tag.toLocaleLowerCase())) out.push(tag);
  }
  return out;
}
