import { DOMParser, DOMSerializer, type Node } from "prosemirror-model";
import { schema } from "./schema";

const parser = DOMParser.fromSchema(schema);
const serializer = DOMSerializer.fromSchema(schema);
/** A document that is never shown: pictures in it are not loaded and styles are not applied. */
const inert = document.implementation.createHTMLDocument("");

export function parse(html: string): Node {
  return parser.parse(new window.DOMParser().parseFromString(html, "text/html").body);
}

/** What only looks like an empty line is empty, exactly as on the server. */
export function serialize(doc: Node): string {
  let picture = false;
  doc.descendants((n) => {
    picture ||= n.type === schema.nodes.image;
  });
  if (!picture && !doc.textContent.trim()) return "";
  const box = inert.createElement("div");
  box.append(serializer.serializeFragment(doc.content, { document: inert }));
  return box.innerHTML;
}

/** Pictures of other sites would not be shown and may disappear any day, so they are not pasted. */
export const clipboardParser = new DOMParser(schema, [{ tag: "img:not([src^='/files/'])", ignore: true }, ...parser.rules]);
