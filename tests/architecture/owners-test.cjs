const assert = require("node:assert");
const { test } = require("node:test");
const { validate } = require("./glossary.cjs");
const {
  append,
  expectFailure,
  expectPass,
  rulesOf,
  run,
  scratch,
  snapshotOf,
  write,
} = require("./memory.cjs");
const { parse, stringify } = require("./yaml.cjs");

const OWNERS = {
  "core-adapter": ["app/src/wire.rs"],
  "application-queue": [
    "app/src/lib.rs",
    "app/src/client.rs",
    "app/src/diagnostics.rs",
    "app/src/front_door.rs",
    "app/src/families.rs",
    "app/src/families/voyage_close.rs",
  ],
  placement: ["app/src/workspace.rs", "app/src/panels.rs", "app/src/scope.rs"],
  content: ["app/src/content.rs", "app/src/content/"],
  presentation: ["contract/", "desktop/"],
};

const table = (owners = OWNERS) =>
  stringify({
    contexts: Object.entries(owners).map(([id, owns]) => ({ id, owns })),
    terms: [],
  });

const EDGE_RULES = rulesOf("intended-edges");
const OWNER_RULES = rulesOf("one-owner-per-module");
const EDGE =
  "rs:voyager_app::diagnostics -> rs:voyager_app::wire (application-queue -> core-adapter)";

function planted(extra = {}) {
  const tree = scratch({
    "app/src/diagnostics.rs": "pub fn report() {}\n",
    "app/src/wire.rs": "pub struct Frame;\n",
    ...extra,
  });
  append(tree, "app/src/lib.rs", "pub mod diagnostics;\npub mod wire;\n");
  return tree;
}

function crossing() {
  const tree = planted();
  append(
    tree,
    "app/src/diagnostics.rs",
    "\nuse crate::wire::Frame as PlantedFrame;\n",
  );
  return tree;
}

test("a tree whose edges stay inside their owners passes", () => {
  expectPass(
    run(planted(), {
      rules: rulesOf("intended-edges", "one-owner-per-module"),
      table: table(),
    }),
  );
});

test("a new edge between owners fails and names the edge", () => {
  expectFailure(
    run(crossing(), { rules: EDGE_RULES, table: table() }),
    `NEW intended-edges: ${EDGE} (app/src/diagnostics.rs:`,
    "if the edge is intended, run npm run architecture:intended and commit intended.yaml",
  );
});

test("a new edge passes once intended.yaml lists it", () => {
  const tree = crossing();
  expectFailure(
    run(tree, { rules: EDGE_RULES, table: table() }),
    `NEW intended-edges: ${EDGE}`,
  );
  const written = run(tree, {
    rules: EDGE_RULES,
    table: table(),
    write: true,
  });
  assert.strictEqual(written.status, 0, written.out + written.err);
  assert.ok(!written.written.includes("planted"));
  assert.ok(written.written.includes("rs:voyager_app::wire"));
  expectPass(
    run(tree, {
      rules: EDGE_RULES,
      table: table(),
      intended: written.written,
    }),
  );
});

test("the listed edges are exactly the cross-owner edges", () => {
  const tree = crossing();
  append(tree, "app/src/client.rs", "\nuse crate::panels as _planted;\n");
  const written = run(tree, {
    rules: EDGE_RULES,
    table: table(),
    write: true,
  });
  assert.strictEqual(written.status, 0, written.out + written.err);
  assert.strictEqual(
    written.written,
    stringify({
      edges: [
        {
          from: "rs:voyager_app::client",
          to: "rs:voyager_app::panels",
          from_owner: "application-queue",
          to_owner: "placement",
        },
        {
          from: "rs:voyager_app::diagnostics",
          to: "rs:voyager_app::wire",
          from_owner: "application-queue",
          to_owner: "core-adapter",
        },
      ],
    }),
  );
  assert.strictEqual(parse(written.written).edges.length, 2);
});

test("an edge that is listed but gone fails as stale", () => {
  const listed = stringify({
    edges: [
      {
        from: "rs:voyager_app::gone",
        to: "rs:voyager_app::wire",
        from_owner: "placement",
        to_owner: "core-adapter",
      },
    ],
  });
  expectFailure(
    run(planted(), { rules: EDGE_RULES, table: table(), intended: listed }),
    "STALE intended-edges: rs:voyager_app::gone -> rs:voyager_app::wire (placement -> core-adapter), remove it from intended.yaml",
  );
});

test("a source file in no context fails and names the file", () => {
  const tree = planted();
  write(tree, "app/src/planted.rs", "pub fn planted() {}\n");
  expectFailure(
    run(tree, { rules: OWNER_RULES, table: table() }),
    "NEW one-owner-per-module: app/src/planted.rs is in no context",
  );
});

test("a source file claimed by two contexts fails and names both", () => {
  const tree = planted({ "app/src/content/package.rs": "pub fn pack() {}\n" });
  const claimed = {
    ...OWNERS,
    placement: [...OWNERS.placement, "app/src/content/package.rs"],
  };
  expectFailure(
    run(tree, { rules: OWNER_RULES, table: table(claimed) }),
    "NEW one-owner-per-module: app/src/content/package.rs is claimed by placement and content",
  );
});

test("a file listed inside another context's folder fails the vocabulary check", () => {
  const named = (id, owns) => ({
    id,
    name: id,
    summary: "A context.",
    guide: `docs/${id}.md`,
    owns,
  });
  const problems = validate(
    {
      contexts: [
        named("placement", [
          "app/src/workspace.rs",
          "app/src/content/package.rs",
        ]),
        named("content", ["app/src/content/"]),
      ],
      terms: [],
    },
    snapshotOf({
      "docs/placement.md": "",
      "docs/content.md": "",
      "app/src/workspace.rs": "",
      "app/src/content/package.rs": "",
    }),
  );
  assert.deepStrictEqual(problems, [
    "app/src/content/package.rs of placement is inside app/src/content/ of content",
  ]);
});
