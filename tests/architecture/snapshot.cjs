const { execFileSync } = require("node:child_process");
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");

function glob(pattern) {
  const escape = (text) => text.replace(/[.+?^${}()|[\]\\]/g, "\\$&");
  const body = pattern
    .split("**/")
    .map((segment) =>
      segment
        .split("**")
        .map((part) => part.split("*").map(escape).join("[^/]*"))
        .join(".*"),
    )
    .join("(?:.*/)?");
  return new RegExp(`^${body}$`);
}

function digest(text, size = 64) {
  return crypto.createHash("sha256").update(text).digest("hex").slice(0, size);
}

function git(repository, args, options = {}) {
  return execFileSync("git", ["-C", repository, ...args], {
    maxBuffer: 1 << 30,
    ...options,
  });
}

function blobId(text) {
  const bytes = Buffer.from(text, "utf8");
  return crypto
    .createHash("sha1")
    .update(`blob ${bytes.length}\0`)
    .update(bytes)
    .digest("hex");
}

function byPath(a, b) {
  return Buffer.compare(Buffer.from(a), Buffer.from(b));
}

function names(output) {
  return output.toString("utf8").split("\0").filter(Boolean);
}

function batch(repository, ids) {
  const unique = [...new Set(ids)];
  const output = git(repository, ["cat-file", "--batch"], {
    input: unique.map((id) => `${id}\n`).join(""),
  });
  const texts = new Map();
  let cursor = 0;
  for (const id of unique) {
    const end = output.indexOf(10, cursor);
    const header = output.toString("utf8", cursor, end).split(" ");
    if (header[0] !== id || header[1] !== "blob")
      throw new Error(`git cat-file did not return blob ${id}`);
    const size = Number(header[2]);
    texts.set(id, output.toString("utf8", end + 1, end + 1 + size));
    cursor = end + 1 + size + 1;
  }
  return texts;
}

class Snapshot {
  constructor(repository, texts, blobs, { tree = null, commit = null } = {}) {
    this.repository = repository;
    this.root = "/snapshot";
    this.tree = tree;
    this.commit = commit;
    this.texts = texts;
    this.blobs = blobs;
    this.split = new Map();
    this.folders = null;
  }
  static at(repository, revision) {
    const tree = git(repository, [
      "rev-parse",
      "--verify",
      `${revision}^{tree}`,
    ])
      .toString()
      .trim();
    const commit =
      git(repository, ["cat-file", "-t", revision]).toString().trim() === "tree"
        ? null
        : git(repository, ["rev-parse", `${revision}^{commit}`])
            .toString()
            .trim();
    const blobs = new Map();
    for (const entry of names(git(repository, ["ls-tree", "-r", "-z", tree]))) {
      const match = /^(\d+) blob ([0-9a-f]+)\t([\s\S]*)$/.exec(entry);
      if (match && match[1] !== "120000") blobs.set(match[3], match[2]);
    }
    const byId = batch(repository, [...blobs.values()]);
    const texts = new Map([...blobs].map(([file, id]) => [file, byId.get(id)]));
    return new Snapshot(repository, texts, blobs, { tree, commit });
  }
  static workingTree(repository) {
    const ignored = new Set(
      names(git(repository, ["ls-files", "-ci", "--exclude-standard", "-z"])),
    );
    const root = fs.realpathSync(repository);
    const folders = new Map();
    const inside = (file) => {
      const folder = path.dirname(file);
      if (!folders.has(folder)) {
        let real = null;
        try {
          real = fs.realpathSync(path.join(repository, folder));
        } catch (error) {
          if (error.code !== "ENOENT" && error.code !== "ENOTDIR") throw error;
        }
        folders.set(folder, real === path.join(root, folder));
      }
      return folders.get(folder);
    };
    const texts = new Map();
    const blobs = new Map();
    for (const file of names(
      git(repository, ["ls-files", "-co", "--exclude-standard", "-z"]),
    ).sort(byPath)) {
      if (ignored.has(file) || texts.has(file) || !inside(file)) continue;
      let stat;
      try {
        stat = fs.lstatSync(path.join(repository, file));
      } catch (error) {
        if (error.code === "ENOENT" || error.code === "ENOTDIR") continue;
        throw error;
      }
      if (!stat.isFile()) continue;
      const text = fs.readFileSync(path.join(repository, file), "utf8");
      texts.set(file, text);
      blobs.set(file, blobId(text));
    }
    return new Snapshot(repository, texts, blobs);
  }
  with(changes) {
    const texts = new Map(this.texts);
    for (const [file, text] of Object.entries(changes))
      if (text === null) texts.delete(file);
      else texts.set(file, text);
    const order = [...texts.keys()].sort(byPath);
    return new Snapshot(
      this.repository,
      new Map(order.map((file) => [file, texts.get(file)])),
      new Map(
        order.map((file) => [
          file,
          file in changes ? blobId(texts.get(file)) : this.blobs.get(file),
        ]),
      ),
    );
  }
  has(file) {
    return this.blobs.has(file);
  }
  read(file) {
    if (!this.texts.has(file))
      throw new Error(`${file} is not in the snapshot`);
    return this.texts.get(file);
  }
  line(file, number) {
    if (!this.split.has(file))
      this.split.set(file, this.read(file).split("\n"));
    return (this.split.get(file)[number - 1] ?? "").trim();
  }
  files(pattern) {
    const regex = glob(pattern);
    return [...this.blobs.keys()].filter((file) => regex.test(file)).sort();
  }
  hasFolder(folder) {
    if (!this.folders) {
      this.folders = new Set([""]);
      for (const file of this.blobs.keys())
        for (
          let parent = path.posix.dirname(file);
          parent !== "." && !this.folders.has(parent);
          parent = path.posix.dirname(parent)
        )
          this.folders.add(parent);
    }
    return this.folders.has(folder);
  }
}

class Graph {
  constructor(snapshot) {
    this.snapshot = snapshot;
    this.nodes = new Map();
    this.edges = new Map();
    this.unresolved = new Map();
    this.coverage = new Map();
    this.cited = new Set();
    this.packages = [];
    this.artifacts = [];
  }
  packageOf(file) {
    return (
      this.packages.find((pack) => file.startsWith(`${pack.directory}/`))?.id ??
      null
    );
  }
  artifactOf(file) {
    return (
      this.artifacts.find(
        ([output]) => file === output || file.startsWith(`${output}/`),
      )?.[1] ?? null
    );
  }
  ownerOf(file) {
    return this.packageOf(file) ?? this.artifactOf(file);
  }
  evidence(file, line) {
    this.cited.add(file);
    return { path: file, line, text: this.snapshot.line(file, line) };
  }
  node(id, fields, evidence) {
    if (!this.nodes.has(id))
      this.nodes.set(id, { id, ...fields, evidence: [] });
    const node = this.nodes.get(id);
    if (evidence) this.attach(node, evidence);
    return node;
  }
  attach(target, evidence) {
    if (
      !target.evidence.some(
        (item) => item.path === evidence.path && item.line === evidence.line,
      )
    )
      target.evidence.push(evidence);
  }
  edge(kind, from, to, evidence, fields = {}) {
    const id = `${kind}(${from},${to})`;
    if (!this.edges.has(id))
      this.edges.set(id, {
        id,
        kind,
        from,
        to,
        ...fields,
        occurrences: 0,
        evidence: [],
      });
    const edge = this.edges.get(id);
    edge.occurrences += 1;
    if (evidence) this.attach(edge, evidence);
    return edge;
  }
  count(token, outcome) {
    if (!this.coverage.has(token))
      this.coverage.set(token, { total: 0, facts: 0, test: 0, unresolved: 0 });
    const entry = this.coverage.get(token);
    entry.total += 1;
    entry[outcome] += 1;
  }
  leave(id, fields) {
    if (!this.unresolved.has(id)) this.unresolved.set(id, { id, ...fields });
  }
}

function relative(from, target) {
  return path.posix.normalize(
    path.posix.join(path.posix.dirname(from), target),
  );
}

function literal(text) {
  const match = /^\s*(?:b?r#*"([\s\S]*?)"#*|"((?:[^"\\]|\\.)*)")\s*,?\s*$/.exec(
    text,
  );
  if (!match) return null;
  return match[1] ?? match[2];
}

module.exports = { digest, Snapshot, Graph, relative, literal, glob };
