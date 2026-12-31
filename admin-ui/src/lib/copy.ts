/** The modern way works only over HTTPS and on localhost, and a shop in a local network may be opened over plain HTTP. */
export async function copy(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // Inside the open dialog, if there is one: everything outside of it cannot be focused.
    const host = document.activeElement?.closest("dialog") ?? document.body;
    const focused = document.activeElement as HTMLElement | null;
    const area = document.createElement("textarea");
    area.value = text;
    area.readOnly = true;
    area.className = "sr-only";
    host.append(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    focused?.focus();
    return ok;
  }
}
