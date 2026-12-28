const fs = require("node:fs");
const path = require("node:path");
const { parse } = require("./yaml.cjs");
const { claims, nested } = require("./owners.cjs");
const { phrases, isText } = require("./vocabulary.cjs");

const MAP = "docs/context-map.md";
const SOURCE = "tests/architecture/vocabulary.yaml";
const TABLE_PREFIX = "tests/architecture/";
const GENERATE = "npm run vocabulary:generate";

function model(table) {
  const contexts = table.contexts ?? [];
  const terms = table.terms ?? [];
  const retired = table.retired ?? [];
  return { contexts, terms, retired };
}

function validate(table, snapshot) {
  const names = [...snapshot.blobs.keys()];
  const { contexts, terms, retired } = model(table);
  const problems = [];
  const contextIds = new Set();
  const claimed = new Map();
  for (const context of contexts) {
    for (const key of ["id", "name", "summary"])
      if (!context[key]) problems.push(`context ${context.id} needs ${key}`);
    if (contextIds.has(context.id))
      problems.push(`context ${context.id} is defined twice`);
    contextIds.add(context.id);
    if (!(context.owns ?? []).length)
      problems.push(`context ${context.id} owns no files`);
    for (const entry of context.owns ?? []) {
      if (!names.some((name) => claims(entry, name)))
        problems.push(`context ${context.id} owns ${entry}, which has no file`);
      if (claimed.has(entry))
        problems.push(
          `${entry} is owned by ${claimed.get(entry)} and ${context.id}`,
        );
      claimed.set(entry, context.id);
    }
  }
  for (const context of contexts)
    for (const used of context.may_use ?? [])
      if (used === context.id || !contextIds.has(used))
        problems.push(
          `context ${context.id} may use ${used}, which is not another context`,
        );
  problems.push(...nested(contexts));
  const byName = new Map();
  for (const term of terms) {
    for (const key of ["term", "context", "meaning"])
      if (!term[key]) problems.push(`term ${term.term} needs ${key}`);
    const key = String(term.term).toLowerCase();
    if (byName.has(key)) problems.push(`term ${term.term} is defined twice`);
    byName.set(key, term);
    if (!contextIds.has(term.context))
      problems.push(`term ${term.term} names unknown context ${term.context}`);
    if (term.meaning && !/[.!?]$/.test(term.meaning))
      problems.push(`term ${term.term} meaning must end with a period`);
  }
  for (const context of contexts)
    for (const used of context.uses ?? []) {
      const term = byName.get(String(used).toLowerCase());
      if (!term)
        problems.push(`context ${context.id} uses unknown term ${used}`);
      else if (term.context === context.id)
        problems.push(`context ${context.id} lists its own term ${used}`);
    }
  for (const entry of retired)
    if (!byName.has(String(entry.term).toLowerCase()))
      problems.push(`retired ${entry.id} names unknown term ${entry.term}`);
  const sources = names.filter(
    (name) =>
      !name.startsWith("docs/") &&
      !name.startsWith("experiments/") &&
      !name.startsWith(TABLE_PREFIX),
  );
  const text = sources
    .map((name) => snapshot.read(name))
    .filter(isText)
    .join("\n");
  for (const term of terms)
    for (const code of term.code ?? [])
      if (!new RegExp(`\\b${code}\\b`).test(text))
        problems.push(`term ${term.term} names code ${code}, which is gone`);
  return problems;
}

function retiredUse(rules, table) {
  const { terms } = model(table);
  const problems = [];
  for (const term of terms)
    for (const rule of rules)
      for (const field of ["term", "meaning"])
        if (phrases(rule, "", String(term[field])).length)
          problems.push(
            `term ${term.term} uses the retired word "${rule.words.join(" ")}" in its ${field}`,
          );
  return problems;
}

function contextMap(table) {
  const { terms, contexts } = model(table);
  const nameOf = (id) => contexts.find((context) => context.id === id)?.name;
  const lines = [
    "# Context map",
    "",
    `Generated from \`${SOURCE}\` by \`${GENERATE}\`. Edit the table, then regenerate.`,
    "",
    "The app is split into bounded contexts. A bounded context is one area of the",
    "app with its own files and its own words. Each context below owns the files",
    "and the words listed with it. A context defines its own words and may use the",
    "words of another context that it lists. A path that ends in neither a slash nor",
    "an extension is a Rust module, which is its file and its folder. The architecture",
    "check fails when code in one context uses a context it may not use.",
  ];
  for (const context of contexts) {
    const own = terms.filter((term) => term.context === context.id);
    lines.push(
      "",
      `## ${context.name}`,
      "",
      context.summary,
      "",
      context.may_use?.length
        ? `Its code may use ${context.may_use.map(nameOf).join(", ")}.`
        : "Its code may use no other context.",
      "",
      "Owns files:",
      "",
      ...context.owns.map((entry) => `- \`${entry}\``),
      "",
      own.length
        ? `It owns the words ${own.map((term) => term.term).join(", ")}.`
        : "It owns no words.",
      "",
      context.uses?.length
        ? `It uses the words ${context.uses.join(", ")}.`
        : "It uses no words.",
    );
  }
  return `${lines.join("\n")}\n`;
}

function documents(table) {
  return new Map([[MAP, contextMap(table)]]);
}

function stale(table, snapshot) {
  return [...documents(table)]
    .filter(
      ([name, text]) => !snapshot.has(name) || snapshot.read(name) !== text,
    )
    .map(([name]) => `${name} is stale, run ${GENERATE}`);
}

function generate(table, repository) {
  for (const [name, text] of documents(table))
    fs.writeFileSync(path.join(repository, name), text);
}

function check(table, snapshot, retired) {
  return [
    ...validate(table, snapshot),
    ...retiredUse(retired, table),
    ...stale(table, snapshot),
  ];
}

function load(file) {
  return parse(fs.readFileSync(file, "utf8"));
}

module.exports = {
  check,
  documents,
  generate,
  validate,
  stale,
  retiredUse,
  load,
};
