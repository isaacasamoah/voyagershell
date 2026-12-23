const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const ROOT = path.join(__dirname, "..");
const PINNED = "cargo-about 0.9.3";
const TEMPLATE = "scripts/notices.hbs";
const INVENTORY = "scripts/notices-inventory.json";
const NOTICE_NAME = /^(notices?|third[_-]?party|license-third-party)/i;
const RULE =
  "----------------------------------------------------------------------";
const NOTICES = "THIRD-PARTY-NOTICES";
const RAN = "notices: regenerated and compared, identical";

function read(root, file) {
  return fs
    .readFileSync(path.join(root, file), "utf8")
    .replaceAll("\r\n", "\n");
}

function field(block, key) {
  const found = new RegExp(`^${key} = "(.*)"$`, "m").exec(block);
  return found ? found[1] : "";
}

function members(root) {
  const found = /^members = \[(.*?)\]/ms.exec(read(root, "Cargo.toml"));
  return [...found[1].matchAll(/"([^"]+)"/g)].map((match) => match[1]);
}

function inputs(root) {
  return [
    "Cargo.lock",
    "Cargo.toml",
    ...members(root).map((member) => `${member}/Cargo.toml`),
    "about.toml",
    TEMPLATE,
    INVENTORY,
  ];
}

function workspaceNames(root) {
  return new Set(
    members(root).map((member) =>
      field(
        read(root, `${member}/Cargo.toml`).split("[dependencies]")[0],
        "name",
      ),
    ),
  );
}

function lockInputs(content, names) {
  return content
    .split("[[package]]")
    .slice(1)
    .map((block) => ({
      name: field(block, "name"),
      version: field(block, "version"),
      source: field(block, "source"),
      checksum: field(block, "checksum"),
    }))
    .filter((pkg) => pkg.source !== "" || !names.has(pkg.name))
    .map((pkg) => [pkg.name, pkg.version, pkg.source, pkg.checksum].join("\t"))
    .sort()
    .join("\n");
}

function manifestInputs(content) {
  let inPackage = false;
  return content
    .split("\n")
    .map((line) => {
      if (line.startsWith("[")) {
        inPackage = line === "[package]" || line === "[workspace.package]";
      }
      return inPackage && line.startsWith("version = ")
        ? 'version = "<workspace version>"'
        : line;
    })
    .join("\n");
}

function inputLine(root, file, names) {
  const content = read(root, file);
  const text =
    file === "Cargo.lock"
      ? lockInputs(content, names)
      : file.endsWith("Cargo.toml")
        ? manifestInputs(content)
        : content;
  const hash = crypto.createHash("sha256").update(text).digest("hex");
  return `Input-SHA256: ${hash} ${file}`;
}

function inputLines(root) {
  const names = workspaceNames(root);
  return inputs(root).map((file) => inputLine(root, file, names));
}

function staleInputs(root, notices) {
  const have = new Set(notices.split("\n"));
  const names = workspaceNames(root);
  return inputs(root).filter((file) => !have.has(inputLine(root, file, names)));
}

function render(root, generated, extra = "") {
  return (
    "VoyagerShell third-party notices\n" +
    "================================\n" +
    "Regenerate with npm run notices:generate.\n\n" +
    `${inputLines(root).join("\n")}\n\n` +
    generated.replaceAll("\r\n", "\n") +
    extra
  );
}

function packageDirs() {
  const result = spawnSync(
    process.env.CARGO || "cargo",
    ["metadata", "--locked", "--format-version", "1"],
    { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28 },
  );
  if (result.error || result.status !== 0) {
    throw new Error(`cargo metadata failed\n${result.stderr}`);
  }
  return new Map(
    JSON.parse(result.stdout).packages.map((pkg) => [
      `${pkg.name} ${pkg.version}`,
      path.dirname(pkg.manifest_path),
    ]),
  );
}

function cratesIn(generated) {
  const found = new Set();
  for (const line of generated.split("\n")) {
    const match = /^ {2}(\S+) (\d\S*)(?: https?:\/\/\S+)?$/.exec(line);
    if (match) {
      found.add(`${match[1]} ${match[2]}`);
    }
  }
  return [...found].sort();
}

function inventorySection(root, dirs) {
  const entries = JSON.parse(read(root, INVENTORY)).sort((a, b) =>
    `${a.crate} ${a.version} ${a.file}`.localeCompare(
      `${b.crate} ${b.version} ${b.file}`,
    ),
  );
  return entries
    .map((entry) => {
      const dir = dirs.get(`${entry.crate} ${entry.version}`);
      if (!dir) {
        throw new Error(
          `${INVENTORY}: ${entry.crate} ${entry.version} is not in the locked graph`,
        );
      }
      const text = fs
        .readFileSync(path.join(dir, entry.file), "utf8")
        .replaceAll("\r\n", "\n")
        .trim();
      return `\n${RULE}\n${entry.crate} ${entry.version}\n${entry.file}\n\n${text}\n`;
    })
    .join("");
}

function squash(text) {
  return text.replace(/\s+/g, "");
}

function noticeFiles(dir) {
  const found = [];
  const walk = (current) => {
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      if (entry.isDirectory()) {
        if (entry.name !== ".git" && entry.name !== "target") {
          walk(path.join(current, entry.name));
        }
      } else if (NOTICE_NAME.test(entry.name)) {
        found.push(path.relative(dir, path.join(current, entry.name)));
      }
    }
  };
  walk(dir);
  return found.sort();
}

function uncarried(crates, dirs, text) {
  const haystack = squash(text);
  const missing = [];
  for (const crate of crates) {
    const dir = dirs.get(crate);
    for (const file of noticeFiles(dir)) {
      const body = squash(fs.readFileSync(path.join(dir, file), "utf8"));
      if (body !== "" && !haystack.includes(body)) {
        missing.push(`${crate} ${file}`);
      }
    }
  }
  return missing;
}

function tool(env = process.env) {
  return env.CARGO_ABOUT || "cargo-about";
}

function toolProblem(executable) {
  const result = spawnSync(executable, ["--version"], { encoding: "utf8" });
  if (result.error || result.status !== 0) {
    return `${executable} is not installed. Install it with: cargo install --locked --version 0.9.3 --features cli cargo-about`;
  }
  const reported = result.stdout.trim();
  if (reported !== PINNED) {
    return `${executable} reports "${reported}", not "${PINNED}"`;
  }
  return null;
}

function generate(executable) {
  const result = spawnSync(
    executable,
    ["generate", "--locked", "--fail", TEMPLATE],
    { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28 },
  );
  if (result.error || result.status !== 0) {
    throw new Error(`cargo-about generate failed\n${result.stderr}`);
  }
  return result.stdout;
}

function firstDifference(expected, actual) {
  const a = expected.split("\n");
  const b = actual.split("\n");
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    if (a[i] !== b[i]) {
      return i + 1;
    }
  }
  return null;
}

function changedInputs(rootDir, base) {
  const watched = [...inputs(rootDir), "scripts/notices.cjs", NOTICES];
  const result = spawnSync(
    "git",
    ["diff", "--name-only", base, "--", ...watched],
    { cwd: rootDir, encoding: "utf8" },
  );
  if (result.error || result.status !== 0) {
    throw new Error(`git diff against ${base} failed\n${result.stderr}`);
  }
  return result.stdout.split("\n").filter(Boolean);
}

function main(argv) {
  let rootDir = ROOT;
  let mode = "write";
  let base = null;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--check" || argv[i] === "--inputs-only") {
      mode = argv[i].slice(2);
    } else if (argv[i] === "--root") {
      rootDir = path.resolve(argv[++i]);
    } else if (argv[i] === "--base") {
      base = argv[++i];
    } else {
      process.stderr.write(
        `notices: unknown argument ${argv[i]}. Use --check, --inputs-only, --base REV or --root DIR.\n`,
      );
      return 2;
    }
  }
  if (base !== null && changedInputs(rootDir, base).length === 0) {
    process.stdout.write(
      `notices: no input changed since ${base}, regeneration not needed\n`,
    );
    return 0;
  }
  if (mode === "inputs-only") {
    const stale = staleInputs(rootDir, read(rootDir, NOTICES));
    if (stale.length > 0) {
      process.stderr.write(
        `notices: ${NOTICES} is stale, its inputs changed: ${stale.join(", ")}. Run npm run notices:generate.\n`,
      );
      return 1;
    }
    process.stdout.write("notices: inputs match\n");
    return 0;
  }
  const executable = tool();
  const problem = toolProblem(executable);
  if (problem) {
    process.stderr.write(`notices: ${problem}\n`);
    return 1;
  }
  const generated = generate(executable);
  const dirs = packageDirs();
  const text = render(rootDir, generated, inventorySection(rootDir, dirs));
  if (mode === "write") {
    fs.writeFileSync(path.join(rootDir, NOTICES), text);
    process.stdout.write(`notices: wrote ${NOTICES}\n`);
    return 0;
  }
  const missing = uncarried(cratesIn(generated), dirs, text);
  if (missing.length > 0) {
    process.stderr.write(
      `notices: these notice files are not carried, add them to ${INVENTORY}: ${missing.join(", ")}\n`,
    );
    return 1;
  }
  const result = compare(rootDir, text);
  (result.status === 0 ? process.stdout : process.stderr).write(
    `${result.message}\n`,
  );
  return result.status;
}

function compare(rootDir, text) {
  const line = firstDifference(text, read(rootDir, NOTICES));
  if (line !== null) {
    return {
      status: 1,
      message: `notices: ${NOTICES} differs from the regenerated text at line ${line}. Run npm run notices:generate.`,
    };
  }
  return { status: 0, message: RAN };
}

if (require.main === module) {
  process.exitCode = main(process.argv.slice(2));
}

module.exports = {
  compare,
  cratesIn,
  inventorySection,
  packageDirs,
  uncarried,
  NOTICES,
  PINNED,
  RAN,
  ROOT,
  firstDifference,
  generate,
  inputs,
  main,
  read,
  render,
  staleInputs,
  tool,
  toolProblem,
};
