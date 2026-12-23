const fs = require("node:fs");
const path = require("node:path");
const { parse } = require("./yaml.cjs");
const { Snapshot, glob } = require("./snapshot.cjs");

const HERE = __dirname;
const TABLE = path.join(HERE, "vocabulary.yaml");

const LOADED = new Map();

function load(text) {
  if (!LOADED.has(text)) LOADED.set(text, table(text));
  return LOADED.get(text);
}

function table(text) {
  const table = parse(text);
  const files = (list) => any((list ?? []).map(glob));
  const bans = (table.bans ?? []).map((ban) => {
    for (const key of ["id", "group", "pattern", "example"])
      if (!ban[key])
        throw Error(`Vocabulary ban needs ${key}: ${JSON.stringify(ban)}`);
    const include = ban.files ? files(ban.files) : () => true;
    const skip = ban.skip ? files(ban.skip) : () => false;
    return {
      ...ban,
      applies: (name) => include(name) && !skip(name),
      regex: new RegExp(ban.pattern),
    };
  });
  const settings = table.settings ?? {};
  const retired = (table.retired ?? []).map(retiredRule);
  const ids = new Set();
  for (const rule of [...bans, ...retired]) {
    if (ids.has(rule.id)) throw Error(`Duplicate vocabulary rule ${rule.id}`);
    ids.add(rule.id);
  }
  const exceptions = table.exceptions ?? [];
  for (const entry of exceptions)
    if (!entry.text || !entry.reason)
      throw Error(
        `Vocabulary exception needs text and reason: ${JSON.stringify(entry)}`,
      );
  return {
    bans,
    retired,
    foreign: new RegExp(
      [
        urlPattern(settings.own ?? []),
        PATH_FOREIGN.source,
        ...exceptions.map((entry) => escape(entry.text)),
      ].join("|"),
      "g",
    ),
    skipped: files(settings.skip),
  };
}

const escape = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const PATH_FOREIGN = /[\w./-]*herdr-app[\w./-]*/;
const URL = /https?:\/\/[^\s)>\]"'`]+/;

function urlPattern(own) {
  const mine = own.map(escape).join("|");
  return mine
    ? `https?:\\/\\/(?!(?:www\\.)?(?:${mine})(?:[/#?]|$))[^\\s)>\\]"'\`]+`
    : URL.source;
}

function shield(table, text) {
  const held = [];
  const masked = text.replace(table.foreign, (match) => {
    held.push(match);
    return `\u0000${held.length - 1}\u0000`;
  });
  return {
    masked,
    restore: (value) => value.replace(/\u0000(\d+)\u0000/g, (_, i) => held[i]),
  };
}

const isText = (text) => !text.includes("\u0000");

const PARTS = /[A-Z]+(?![a-z])|[A-Z]?[a-z]+/g;
const JOINER =
  /^[ \t_-]*(?:\r?\n[ \t]*(?:(?:\/\/[/!]?|#+|\*+|>+)[ \t]*)?[ \t_-]*)?$/;

function retiredRule(entry) {
  for (const key of ["id", "group", "words", "term"])
    if (!entry[key])
      throw Error(`Retired word needs ${key}: ${JSON.stringify(entry)}`);
  return {
    ...entry,
    words: String(entry.words).toLowerCase().split(" "),
    allow: (entry.allow ?? []).map((item) => ({
      pattern: new RegExp(item.pattern ?? item, "g"),
      applies: item.files ? any(item.files.map(glob)) : () => true,
    })),
    skipped: any((entry.skip ?? []).map(glob)),
  };
}

function any(matchers) {
  return (name) => matchers.some((regex) => regex.test(name));
}

function tokens(text) {
  const found = [];
  for (const run of text.matchAll(/[A-Za-z]+/g))
    for (const part of run[0].matchAll(PARTS))
      found.push({
        raw: part[0],
        word: part[0].toLowerCase(),
        start: run.index + part.index,
        end: run.index + part.index + part[0].length,
      });
  return found;
}

function unallowed(rule, name, text) {
  return rule.allow
    .filter((item) => item.applies(name))
    .reduce(
      (kept, item) =>
        kept.replace(item.pattern, (match) =>
          match.replace(/[^\n]/g, "\u0001"),
        ),
      text,
    );
}

function phrases(rule, name, text) {
  const list = tokens(unallowed(rule, name, text));
  const last = rule.words.length - 1;
  const hits = [];
  for (let at = 0; at + last < list.length; at += 1) {
    const matched = rule.words.every((word, offset) => {
      const token = list[at + offset];
      if (
        token.word !== word &&
        !(offset === last && token.word === `${word}s`)
      )
        return false;
      return (
        offset === 0 ||
        JOINER.test(text.slice(list[at + offset - 1].end, token.start))
      );
    });
    if (matched) hits.push(list.slice(at, at + last + 1));
  }
  return hits;
}

function lineStarts(text) {
  const starts = [0];
  for (
    let index = text.indexOf("\n");
    index >= 0;
    index = text.indexOf("\n", index + 1)
  )
    starts.push(index + 1);
  return starts;
}

function lineOf(starts, position) {
  let low = 0;
  let high = starts.length - 1;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if (starts[middle] <= position) low = middle;
    else high = middle - 1;
  }
  return low;
}

function fileHits(table, name, source) {
  const hits = [];
  const seen = new Set();
  const record = (key, line, text, rule) => {
    const mark = `${key}\0${line}`;
    if (seen.has(mark)) return;
    seen.add(mark);
    hits.push([key, { file: name, line, text, rule }]);
  };
  const { masked } = shield(table, source);
  const lines = masked.split("\n");
  for (const ban of table.bans) {
    if (!ban.applies(name)) continue;
    lines.forEach((text, index) => {
      if (ban.regex.test(text)) record(ban.group, index + 1, text, ban.id);
    });
  }
  const starts = lineStarts(masked);
  for (const rule of table.retired) {
    if (rule.skipped(name)) continue;
    for (const hit of phrases(rule, name, masked)) {
      const index = lineOf(starts, hit[0].start);
      record(rule.group, index + 1, lines[index], rule.id);
    }
  }
  return hits;
}

const SCANNED = new WeakMap();

function scan(table, names, read) {
  if (!SCANNED.has(table)) SCANNED.set(table, new Map());
  const scanned = SCANNED.get(table);
  const found = new Map();
  for (const name of new Set(names)) {
    if (table.skipped(name)) continue;
    const source = read(name);
    if (!isText(source)) continue;
    const cached = scanned.get(name);
    const hits =
      cached?.source === source ? cached.hits : fileHits(table, name, source);
    scanned.set(name, { source, hits });
    for (const [key, hit] of hits) {
      if (!found.has(key)) found.set(key, []);
      found.get(key).push(hit);
    }
  }
  return found;
}

function scanSnapshot(table, snapshot) {
  return scan(table, snapshot.blobs.keys(), (name) => snapshot.read(name));
}

function report(found, table) {
  const lines = [...found]
    .sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([key, hits]) => `${String(hits.length).padStart(5)}  ${key}`);
  return `${lines.join("\n")}\n`;
}

function main(args) {
  const option = (name, fallback) =>
    args.includes(name) ? args[args.indexOf(name) + 1] : fallback;
  const repository = path.resolve(
    option("--repository", path.join(HERE, "../..")),
  );
  const tablePath = option("--table") ? path.resolve(option("--table")) : TABLE;
  const table = load(fs.readFileSync(tablePath, "utf8"));
  const glossary = require("./glossary.cjs");
  const raw = glossary.load(tablePath);
  if (args.includes("--generate")) {
    glossary.generate(raw, repository);
    process.stdout.write("glossary and context map written\n");
    return;
  }
  const snapshot = Snapshot.workingTree(repository);
  const found = scanSnapshot(table, snapshot);
  process.stdout.write(report(found, table));
  const show = option("--show");
  for (const hit of found.get(show) ?? [])
    process.stdout.write(
      `${hit.file}:${hit.line}: ${hit.text.trim().slice(0, 160)}\n`,
    );
  const problems = glossary.check(raw, snapshot, table.retired);
  for (const problem of problems) process.stdout.write(`${problem}\n`);
  process.stdout.write(found.size || problems.length ? "FAIL\n" : "PASS\n");
  process.exitCode = found.size || problems.length ? 1 : 0;
}

module.exports = {
  load,
  scan,
  scanSnapshot,
  phrases,
  isText,
  TABLE,
};

if (require.main === module) main(process.argv.slice(2));
