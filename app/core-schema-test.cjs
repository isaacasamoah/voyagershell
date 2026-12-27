const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

const released = JSON.parse(
  fs.readFileSync(path.join(__dirname, "core-schema-0.1.18.json"), "utf8"),
);

function check(schema, spacing) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), "core-schema-"));
  try {
    const file = path.join(directory, "schema.json");
    fs.writeFileSync(file, JSON.stringify(schema, null, spacing));
    return spawnSync(
      process.execPath,
      [path.join(__dirname, "core-schema.cjs"), "--check", file],
      { encoding: "utf8" },
    );
  } finally {
    fs.rmSync(directory, { recursive: true, force: true });
  }
}

test("the released 0.1.18 schema passes the check whatever its spacing", () => {
  for (const spacing of [0, 2, 4]) {
    const result = check(released, spacing);
    assert.equal(result.status, 0, result.stderr);
  }
});

test("a schema of another Core release is refused", () => {
  const other = {
    ...released,
    info: { ...released.info, version: "0.1.19" },
  };
  const result = check(other);
  assert.notEqual(result.status, 0);
  assert.match(
    result.stderr,
    /Core schema is 0\.1\.19; restore the released Core 0\.1\.18 schema/,
  );
});

test("a 0.1.18 schema whose canonical SHA-256 changed is refused", () => {
  const changed = {
    ...released,
    components: {
      ...released.components,
      schemas: { ...released.components.schemas, Extra: { type: "string" } },
    },
  };
  const result = check(changed);
  assert.notEqual(result.status, 0);
  assert.match(
    result.stderr,
    /Core schema differs from the released 0\.1\.18 schema/,
  );
});
