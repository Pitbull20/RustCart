// Writes src/api/client.gen.ts from openapi.json. With --check only compares and fails if they differ.
//
// Our own generator because the server describes itself with a small, known part of OpenAPI. Anything
// outside of it stops the build here instead of turning into a silent `any`.
import { readFileSync, writeFileSync } from "node:fs";

const input = new URL("../openapi.json", import.meta.url);
const output = new URL("../src/api/client.gen.ts", import.meta.url);
const PREFIX = "/api/admin/v1";
const doc = JSON.parse(readFileSync(input, "utf8"));

const known = new Set(
  "type required format items description additionalProperties properties $ref oneOf allOf minimum maximum enum default title propertyNames".split(
    " ",
  ),
);
const key = (name) => (/^[a-z_$][\w$]*$/i.test(name) ? name : JSON.stringify(name));
const camel = (name) => name.replace(/_([a-z])/g, (_, c) => c.toUpperCase());

function type(s, where) {
  const strange = Object.keys(s).filter((k) => !known.has(k));
  if (strange.length) throw new Error(`${where}: teach scripts/generate-api.mjs about ${strange.join(", ")}`);
  if (s.$ref) return s.$ref.split("/").pop();
  if (s.oneOf) return s.oneOf.map((x) => type(x, where)).join(" | ");
  // A model with a few more fields next to it.
  if (s.allOf) return s.allOf.map((x) => type(x, where)).join(" & ");
  if (s.enum) return s.enum.map((v) => JSON.stringify(v)).join(" | ");
  if (Array.isArray(s.type)) return s.type.map((t) => type({ ...s, type: t }, where)).join(" | ");
  switch (s.type) {
    case "string":
      return s.format === "binary" ? "Blob" : "string";
    case "integer":
    case "number":
      return "number";
    case "boolean":
      return "boolean";
    case "null":
      return "null";
    case "array": {
      const item = type(s.items, where);
      return item.includes("|") ? `(${item})[]` : `${item}[]`;
    }
    case "object":
      if (s.properties) return `{\n${fields(s, where)}\n}`;
      return `Record<string, ${typeof s.additionalProperties === "object" ? type(s.additionalProperties, where) : "unknown"}>`;
  }
  throw new Error(`${where}: unknown type ${JSON.stringify(s.type)}`);
}
function comment(text, indent = "") {
  if (!text) return "";
  const lines = text.trim().split("\n");
  return lines.length === 1
    ? `${indent}/** ${lines[0]} */\n`
    : `${indent}/**\n${lines.map((l) => `${indent} * ${l}\n`).join("")}${indent} */\n`;
}
function fields(s, where) {
  return Object.entries(s.properties ?? {})
    .map(
      ([name, p]) =>
        `${comment(p.description, "  ")}  ${key(name)}${s.required?.includes(name) ? "" : "?"}: ${type(p, `${where}.${name}`)};`,
    )
    .join("\n");
}

function operation(path, method, op) {
  const where = `${method.toUpperCase()} ${path}`;
  if (!path.startsWith(`${PREFIX}/`)) throw new Error(`${where}: expected to be under ${PREFIX}`);
  const parameters = op.parameters ?? [];
  const args = parameters.map((p) => `${key(p.name)}${p.required ? "" : "?"}: ${type(p.schema, where)}`);
  const extra = [];
  const query = parameters.filter((p) => p.in === "query").map((p) => `${key(p.name)}: a.${p.name}`);
  if (query.length) extra.push(`query: { ${query.join(", ")} }`);
  if (op.requestBody) {
    const [[kind, content]] = Object.entries(op.requestBody.content);
    if (kind !== "application/json" && kind !== "multipart/form-data") throw new Error(`${where}: body ${kind}`);
    args.push(`body: ${type(content.schema, where)}`);
    extra.push(kind === "application/json" ? "body: a.body" : "form: a.body");
  }
  const url = path.slice(PREFIX.length).replace(/\{(\w+)\}/g, (_, name) => `\${encodeURIComponent(a.${name})}`);
  const quoted = url.includes("${") ? `\`${url}\`` : JSON.stringify(url);
  const good = Object.entries(op.responses).find(([status]) => status.startsWith("2"));
  if (!good) throw new Error(`${where}: no successful response`);
  // A file is not read by scripts: the browser saves it from its address.
  if (good[1].content && !good[1].content["application/json"]) {
    return `${comment(op.summary ?? op.description)}export const ${camel(op.operationId)}Url = (a: { ${args.join("; ")} } = {}) =>
  address(${quoted}, { ${parameters.map((p) => `${key(p.name)}: a.${p.name}`).join(", ")} });`;
  }
  const answer = good[1].content ? type(good[1].content["application/json"].schema, where) : "void";
  const optional = parameters.every((p) => !p.required) && !op.requestBody;
  const input = args.length ? `a: { ${args.join("; ")} }${optional ? " = {}" : ""}, ` : "";
  extra.push("signal");
  return `${comment(op.summary ?? op.description)}export const ${camel(op.operationId)} = (${input}signal?: AbortSignal) =>
  send<${answer}>("${method.toUpperCase()}", ${quoted}, { ${extra.join(", ")} });`;
}

const types = Object.entries(doc.components.schemas).map(([name, s]) =>
  s.properties && s.type === "object"
    ? `${comment(s.description)}export interface ${name} {\n${fields(s, name)}\n}`
    : `${comment(s.description)}export type ${name} = ${type(s, name)};`,
);
const operations = Object.entries(doc.paths).flatMap(([path, methods]) =>
  Object.entries(methods).map(([m, op]) => operation(path, m, op)),
);
const text = `// Generated from openapi.json by \`npm run generate\`. Do not edit.
import { address, send } from "./http";

${types.join("\n\n")}

${operations.join("\n\n")}
`;

if (process.argv.includes("--check")) {
  if (readFileSync(output, "utf8").replaceAll("\r\n", "\n") !== text) {
    console.error("src/api/client.gen.ts does not match openapi.json: run `npm run generate`");
    process.exit(1);
  }
  console.log("The API client matches openapi.json");
} else {
  writeFileSync(output, text);
}
