const BOLD = /font-weight:\s*(bold|[6-9]00)/i;
const ITALIC = /font-style:\s*italic/i;

/**
 * Google Docs and Word write bold and italic as styles, and wrap everything into a tag that looks bold but is not.
 * Styles themselves are dropped: the shop has its own look, and the browser would complain about every one of them.
 */
export function cleanPasted(html: string): string {
  const { body } = new DOMParser().parseFromString(html, "text/html");
  for (const e of body.querySelectorAll<HTMLElement>("[style]")) {
    const style = e.getAttribute("style") ?? "";
    e.removeAttribute("style");
    if (/^(b|strong)$/i.test(e.tagName) && /font-weight:\s*(normal|400)/i.test(style)) {
      e.replaceWith(...e.childNodes);
      continue;
    }
    if (e.tagName !== "SPAN") continue;
    for (const [sign, tag] of [
      [BOLD, "strong"],
      [ITALIC, "em"],
    ] as const) {
      if (!sign.test(style)) continue;
      const around = body.ownerDocument.createElement(tag);
      around.append(...e.childNodes);
      e.append(around);
    }
  }
  return body.innerHTML;
}
