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
const { stringify } = require("./yaml.cjs");

const OWNERS = {
  "core-adapter": ["app/src/wire"],
  "application-queue": [
    "app/src/lib",
    "app/src/client",
    "app/src/front_door",
    "app/src/families",
  ],
  placement: ["app/src/workspace", "app/src/panels", "app/src/scope"],
  content: ["app/src/content"],
  presentation: ["contract/", "desktop/"],
};
const MAY_USE = { "application-queue": ["core-adapter", "content"] };

const table = (owners = OWNERS, mayUse = MAY_USE) =>
  stringify({
    contexts: Object.entries(owners).map(([id, owns]) => ({
      id,
      owns,
      may_use: mayUse[id] ?? [],
    })),
    terms: [],
  });

const DIRECTION_RULES = rulesOf("context-direction");
const OWNER_RULES = rulesOf("one-owner-per-module");

function planted(extra = {}) {
  const tree = scratch({
    "app/src/client/core_calls.rs": "pub fn dial() {}\n",
    "app/src/wire.rs": "pub struct Frame;\n",
    ...extra,
  });
  append(tree, "app/src/lib.rs", "pub mod wire;\n");
  append(tree, "app/src/client.rs", "pub mod core_calls;\n");
  return tree;
}

test("a module entry claims the module's file and its folder, and an allowed use passes", () => {
  const tree = planted();
  append(tree, "app/src/client/core_calls.rs", "use crate::wire::Frame;\n");
  expectPass(
    run(tree, {
      rules: rulesOf("context-direction", "one-owner-per-module"),
      table: table(),
    }),
  );
});

test("a use against the allowed direction fails, names both contexts and says what to do", () => {
  const tree = planted();
  append(tree, "app/src/wire.rs", "use crate::client::core_calls::dial;\n");
  expectFailure(
    run(tree, { rules: DIRECTION_RULES, table: table() }),
    "NEW context-direction: rs:voyager_app::wire -> rs:voyager_app::client::core_calls (core-adapter -> application-queue) (app/src/wire.rs:2)",
    "core-adapter may use no other context, so move the shared code into a context both may use or have application-queue call core-adapter",
  );
});

test("a context that lists some contexts still may not use the others", () => {
  const tree = planted();
  append(tree, "app/src/client.rs", "use crate::panels::show;\n");
  expectFailure(
    run(tree, { rules: DIRECTION_RULES, table: table() }),
    "(application-queue -> placement)",
    "application-queue may use core-adapter, content, so move",
  );
});

test("a grouped import that ends in a comma is not a use of the crate root", () => {
  const tree = planted();
  append(
    tree,
    "app/src/panels.rs",
    "use crate::{\n    scope::within as _planted,\n};\n",
  );
  expectPass(run(tree, { rules: DIRECTION_RULES, table: table() }));
});

test("a module whose name starts with another module's name is not claimed by it", () => {
  const tree = planted({ "app/src/wire_tap.rs": "" });
  expectFailure(
    run(tree, { rules: OWNER_RULES, table: table() }),
    "NEW one-owner-per-module: app/src/wire_tap.rs is in no context, list its module or folder under one context in vocabulary.yaml",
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
    placement: [...OWNERS.placement, "app/src/content/package"],
  };
  expectFailure(
    run(tree, { rules: OWNER_RULES, table: table(claimed) }),
    "NEW one-owner-per-module: app/src/content/package.rs is claimed by placement and content",
  );
});

test("a context that may use itself or an unknown context fails the vocabulary check", () => {
  const problems = validate(
    {
      contexts: [
        {
          id: "content",
          name: "Content",
          summary: "A context.",
          owns: ["app/src/content"],
          may_use: ["content", "gone"],
        },
      ],
      terms: [],
    },
    snapshotOf({ "app/src/content.rs": "" }),
  );
  assert.deepStrictEqual(problems, [
    "context content may use content, which is not another context",
    "context content may use gone, which is not another context",
  ]);
});

test("a file listed inside another context's folder fails the vocabulary check", () => {
  const named = (id, owns) => ({
    id,
    name: id,
    summary: "A context.",
    owns,
  });
  const problems = validate(
    {
      contexts: [
        named("placement", ["app/src/workspace.rs", "app/src/content/package"]),
        named("content", ["app/src/content"]),
      ],
      terms: [],
    },
    snapshotOf({
      "app/src/workspace.rs": "",
      "app/src/content/package.rs": "",
    }),
  );
  assert.deepStrictEqual(problems, [
    "app/src/content/package of placement is inside app/src/content of content",
  ]);
});

const CYCLES = rulesOf("no-module-cycles");
const INSIDE = {
  "app/src/client.rs": "mod owner;\nmod reply;\npub fn go() {}\n",
  "app/src/client/owner.rs": "use super::reply::Reply;\npub struct Owner;\n",
  "app/src/client/reply.rs": "pub struct Reply;\n",
};

test("two files in one folder that use each other fail, and one that uses the other passes", () => {
  const tree = scratch(INSIDE);
  expectPass(run(tree, { rules: CYCLES }));
  append(tree, "app/src/client/reply.rs", "use super::owner::Owner;\n");
  expectFailure(
    run(tree, { rules: CYCLES }),
    "NEW no-module-cycles: rs:voyager_app::client::owner <-> rs:voyager_app::client::reply, move what they share into one of them or a third module",
  );
});

test("a cycle through a file deeper in a sibling's folder fails", () => {
  const tree = scratch(INSIDE);
  append(tree, "app/src/client/reply.rs", "mod wait;\n");
  write(
    tree,
    "app/src/client/reply/wait.rs",
    "use crate::client::owner::Owner;\n",
  );
  expectFailure(
    run(tree, { rules: CYCLES }),
    "NEW no-module-cycles: rs:voyager_app::client::owner <-> rs:voyager_app::client::reply",
  );
});

const VOICE_RULES = rulesOf("voice-reaches-voyager-through-its-adapter");

function voice(source) {
  const tree = scratch({
    "app/src/voice.rs": "mod layer;\n",
    "app/src/voice/layer.rs": source,
    "app/src/voyager.rs": "pub mod agent;\npub mod start;\n",
    "app/src/voyager/agent.rs": "pub fn knows() {}\n",
    "app/src/voyager/start.rs": "pub fn begin() {}\n",
    "app/src/voyager_adapter.rs": "pub fn say() {}\n",
  });
  append(
    tree,
    "app/src/lib.rs",
    "mod voice;\nmod voyager;\nmod voyager_adapter;\n",
  );
  return tree;
}

test("voice that uses the Voyager adapter passes", () => {
  expectPass(
    run(voice("use crate::voyager_adapter::say;\n"), { rules: VOICE_RULES }),
  );
});

test("voice that imports voyager or anything inside it fails and names the adapter", () => {
  for (const [source, target] of [
    ["use crate::voyager;\nfn f() {\n    voyager::agent::knows();\n}\n", ""],
    ["use crate::voyager::agent::knows;\n", "::agent"],
    ["use crate::voyager::start;\n", "::start"],
  ])
    expectFailure(
      run(voice(source), { rules: VOICE_RULES }),
      `NEW voice-reaches-voyager-through-its-adapter: uses(rs:voyager_app::voice::layer,rs:voyager_app::voyager${target})`,
      "go through voyager_adapter, and add what is missing there",
    );
});
