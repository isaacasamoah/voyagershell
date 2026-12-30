const { createHash } = require("node:crypto");
const { readFileSync, writeFileSync } = require("node:fs");
const { join } = require("node:path");

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (!value || typeof value !== "object") return value;
  return Object.fromEntries(
    Object.keys(value)
      .sort()
      .map((key) => [key, canonical(value[key])]),
  );
}
const minimum = {
  version: "0.1.18",
  digest: "7dc7e3e4d4eb0084b5ae48ae73b8145fe96034e22e6f9db94761e4015b87dea8",
};
const raw = readFileSync(
  process.argv[3] ?? join(__dirname, `core-schema-${minimum.version}.json`),
);
const schema = JSON.parse(raw);
const digest = createHash("sha256")
  .update(JSON.stringify(canonical(schema)))
  .digest("hex");
if (schema.info?.version !== minimum.version)
  throw Error(
    `Core schema is ${schema.info?.version}; restore the released Core ${minimum.version} schema from its release tarball`,
  );
if (digest !== minimum.digest)
  throw Error(
    `Core schema differs from the released ${minimum.version} schema`,
  );
const definitions = {};
const references = new Set();
function convert(value) {
  if (Array.isArray(value)) return value.map(convert);
  if (!value || typeof value !== "object") return value;
  return Object.fromEntries(
    Object.entries(value).map(([key, item]) => {
      if (key === "$ref" && item.startsWith("#/components/schemas/")) {
        const name = item.slice("#/components/schemas/".length);
        references.add(name);
        return [key, `#/definitions/${name}`];
      }
      return [key, convert(item)];
    }),
  );
}
for (const [method, name] of [
  ["hello", "HelloParams"],
  ["doc.get", "DocGetParams"],
  ["doc.set", "DocSetParams"],
  ["terminal.get", "GetParams"],
  ["server.stop", "StopParams"],
  ["server.status", "StatusParams"],
  ["terminal.run", "RunParams"],
  ["terminal.attach", "AttachParams"],
  ["terminal.list", "ListParams"],
  ["terminal.read", "ReadParams"],
  ["terminal.send", "SendParams"],
  ["terminal.interrupt", "InterruptParams"],
  ["terminal.kill", "KillParams"],
  ["terminal.label", "LabelParams"],
  ["events.subscribe", "SubscribeParams"],
]) {
  const entry = schema.methods.find((item) => item.name === method);
  if (!entry) throw Error(`Core method missing: ${method}`);
  definitions[name] = convert({
    type: "object",
    properties: Object.fromEntries(
      entry.params.map((parameter) => [parameter.name, parameter.schema]),
    ),
    required: entry.params
      .filter((parameter) => parameter.required)
      .map((parameter) => parameter.name),
  });
  convert(entry.result.schema);
}
for (const name of references) {
  if (!schema.components.schemas[name])
    throw Error(`Core definition missing: ${name}`);
  definitions[name] = convert(schema.components.schemas[name]);
}
if (JSON.stringify(definitions).includes('"additionalProperties":false'))
  throw Error("Core schema closes an object; replies must tolerate new fields");
const output =
  JSON.stringify(
    {
      $schema: "http://json-schema.org/draft-07/schema#",
      title: "CoreMessages",
      description: `Herdr Core ${minimum.version} messages`,
      type: "object",
      definitions,
      properties: {
        runParams: { $ref: "#/definitions/RunParams" },
        runResult: { $ref: "#/definitions/RunResult" },
        attachParams: { $ref: "#/definitions/AttachParams" },
        attachResult: { $ref: "#/definitions/AttachResult" },
        subscribeParams: { $ref: "#/definitions/SubscribeParams" },
        subscribeResult: { $ref: "#/definitions/SubscribeResult" },
      },
    },
    null,
    2,
  ) + "\n";
const file = join(__dirname, "core-schema.json");
if (process.argv[2] === "--write") writeFileSync(file, output);
else if (process.argv[2] === "--check") {
  if (readFileSync(file, "utf8") !== output)
    throw Error(
      "Core schema drift; run npm run core-schema:generate and commit app/core-schema.json",
    );
} else throw Error("Expected --write or --check");
