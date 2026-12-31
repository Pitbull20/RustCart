import { type MarkSpec, type NodeSpec, Schema } from "prosemirror-model";
import { tableNodes } from "prosemirror-tables";

// The document can hold exactly what the server keeps when it cleans descriptions, written the same way. So what has
// been saved comes back unchanged, and the form does not think that there is something to save again.

const ADDRESS = /^(https?:|mailto:|tel:|\/|#|\?)/i;
export const isAddress = (href: string) => ADDRESS.test(href.trim());

const heading = (tag: string, level: number) => ({ tag, attrs: { level } });
const nodes: Record<string, NodeSpec> = {
  doc: { content: "(block | table)+" },
  paragraph: { content: "inline*", group: "block", parseDOM: [{ tag: "p" }], toDOM: () => ["p", 0] },
  heading: {
    attrs: { level: { default: 2 } },
    content: "inline*",
    group: "block",
    defining: true,
    // The first level is the name of the product itself.
    parseDOM: [heading("h1", 2), heading("h2", 2), heading("h3", 3), heading("h4", 4), heading("h5", 4), heading("h6", 4)],
    toDOM: (n) => [`h${n.attrs.level}`, 0],
  },
  blockquote: {
    content: "block+",
    group: "block",
    defining: true,
    parseDOM: [{ tag: "blockquote" }],
    toDOM: () => ["blockquote", 0],
  },
  horizontal_rule: { group: "block", parseDOM: [{ tag: "hr" }], toDOM: () => ["hr"] },
  bullet_list: { content: "list_item+", group: "block", parseDOM: [{ tag: "ul" }], toDOM: () => ["ul", 0] },
  ordered_list: {
    attrs: { start: { default: 1 } },
    content: "list_item+",
    group: "block",
    parseDOM: [{ tag: "ol", getAttrs: (d) => ({ start: Number(d.getAttribute("start") ?? 1) || 1 }) }],
    toDOM: (n) => ["ol", { start: n.attrs.start === 1 ? null : n.attrs.start }, 0],
  },
  list_item: { content: "paragraph block*", defining: true, parseDOM: [{ tag: "li" }], toDOM: () => ["li", 0] },
  ...tableNodes({ cellContent: "block+", cellAttributes: {} }),
  text: { group: "inline" },
  image: {
    attrs: { src: {}, alt: { default: "" }, title: { default: null }, width: { default: null }, height: { default: null } },
    inline: true,
    group: "inline",
    draggable: true,
    parseDOM: [
      {
        tag: "img[src]",
        getAttrs(d) {
          const of = (name: string) => d.getAttribute(name);
          const src = of("src") ?? "";
          // The server throws away pictures that are written right in the text.
          if (/^(data|blob):/i.test(src)) return false;
          return { src, alt: of("alt") ?? "", title: of("title"), width: of("width"), height: of("height") };
        },
      },
    ],
    toDOM: (n) => ["img", n.attrs],
  },
  hard_break: { inline: true, group: "inline", selectable: false, parseDOM: [{ tag: "br" }], toDOM: () => ["br"] },
};

const simple = (tag: string, ...others: string[]): MarkSpec => ({
  parseDOM: [tag, ...others].map((t) => ({ tag: t })),
  toDOM: () => [tag, 0],
});
const marks: Record<string, MarkSpec> = {
  link: {
    attrs: { href: {}, title: { default: null } },
    inclusive: false,
    parseDOM: [
      {
        tag: "a[href]",
        getAttrs(d) {
          const href = d.getAttribute("href") ?? "";
          return isAddress(href) && { href, title: d.getAttribute("title") };
        },
      },
    ],
    // The server adds the same `rel` to every link.
    toDOM: (m) => ["a", { href: m.attrs.href, title: m.attrs.title, rel: "noopener noreferrer" }, 0],
  },
  strong: simple("strong", "b"),
  em: simple("em", "i"),
  strike: simple("s", "strike", "del"),
  // There are no buttons for these, but they must not disappear from texts that came from elsewhere.
  underline: simple("u", "ins"),
  sub: simple("sub"),
  sup: simple("sup"),
  code: simple("code"),
};

export const schema = new Schema({ nodes, marks });
