const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { test } = require("node:test");
const ts = require("typescript");
const workspaceSource = require("./workspace-fixture.cjs");

const root = path.join(__dirname, "..");
const git = (...args) =>
  execFileSync("git", args, { cwd: root, encoding: "utf8" });
const current = (file) =>
  fs.existsSync(path.join(root, file))
    ? fs.readFileSync(path.join(root, file), "utf8")
    : "";
const parse = (source) =>
  ts.createSourceFile("source.ts", source, ts.ScriptTarget.ES2022, true);

function release() {
  const [tag] = git("tag", "--list", "v*", "--sort=-version:refname").split(
    "\n",
  );
  assert.ok(
    tag,
    "no release tag here; fetch the tags from the upstream repository: git fetch https://github.com/isaacasamoah/voyagershell --tags",
  );
  return tag;
}

function exported(source) {
  return parse(source).statements.flatMap((statement) => {
    if (ts.isExportDeclaration(statement))
      return statement.exportClause.elements.map((item) => item.name.text);
    const modifiers = ts.getCombinedModifierFlags(statement);
    if (modifiers & ts.ModifierFlags.Default) return ["default"];
    if (!(modifiers & ts.ModifierFlags.Export)) return [];
    return statement.declarationList
      ? statement.declarationList.declarations.map((item) => item.name.text)
      : [statement.name.text];
  });
}

function canvasMembers(source) {
  const canvas = parse(source).statements.find(
    (node) => ts.isClassDeclaration(node) && node.name?.text === "Canvas",
  );
  return (canvas?.members ?? [])
    .filter(
      (member) =>
        member.name &&
        !(ts.getCombinedModifierFlags(member) & ts.ModifierFlags.Private),
    )
    .map((member) => member.name.getText());
}

function keptNames(source) {
  const found = [];
  const visit = (node) => {
    if (ts.isVariableDeclaration(node) && node.name.getText() === "names")
      found.push(...node.initializer.properties.map((p) => p.name.getText()));
    ts.forEachChild(node, visit);
  };
  visit(parse(source));
  return found;
}

function canvasWith(added) {
  const Canvas = vm.runInNewContext(`${workspaceSource("")}\nCanvas`, {
    View: class {},
  });
  Object.assign(Canvas.prototype, added);
  return new Canvas();
}

test("a canvas file keeps every export of the last release", () => {
  const tag = release();
  const files = git("ls-tree", "--name-only", tag, "desktop/canvas/")
    .split("\n")
    .filter((file) => file.endsWith(".js"));
  assert.ok(files.length, `${tag} has no canvas files`);
  for (const file of files) {
    const now = exported(current(file));
    const lost = exported(git("show", `${tag}:${file}`)).filter(
      (name) => !now.includes(name),
    );
    assert.deepEqual(
      lost,
      [],
      `${file} lost ${lost.join(", ")}, which ${tag} exports. A released name stays: restore or re-export it.`,
    );
  }
});

test("the canvas keeps every member name of the last release", () => {
  const tag = release();
  const now = new Set([
    ...canvasMembers(current("desktop/canvas/main.ts")),
    ...keptNames(current("desktop/canvas/canvas-names.ts")),
  ]);
  const lost = canvasMembers(
    git("show", `${tag}:desktop/canvas/main.ts`),
  ).filter((name) => !now.has(name));
  assert.deepEqual(
    lost,
    [],
    `the canvas lost ${lost.join(", ")}, which ${tag} has. A released name stays: forward it in desktop/canvas/canvas-names.ts.`,
  );
});

test("a method added to the canvas replaces the one kept under its name", () => {
  const added = () => {};
  assert.equal(canvasWith({ openSplit: added }).openSplit, added);
});

test("an added method is also the one the moved code calls", () => {
  const closed = [];
  const canvas = canvasWith({
    closeName: (editing) => closed.push(editing),
  });
  canvas.run = (action, cx, done) => done({ status: "applied" }, cx);
  const editing = { name: "Renamed" };
  canvas.saveName(editing, {});
  assert.deepEqual(closed, [editing]);
});
