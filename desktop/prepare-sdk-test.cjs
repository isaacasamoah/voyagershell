const assert = require("node:assert/strict");
const { execFileSync, spawnSync } = require("node:child_process");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");

const script = fs.readFileSync(path.join(__dirname, "prepare-sdk.py"), "utf8");
const patchNames = [...script.matchAll(/"patches" \/ "([^"]+)"/g)].map(
  (match) => match[1],
);
const linuxPatchNames = patchNames.filter((name) =>
  name.startsWith("gpui-linux-"),
);
const sdkPatchNames = patchNames.filter(
  (name) => !linuxPatchNames.includes(name),
);
const linuxVersion = script.match(/^LINUX_VERSION = "([^"]+)"$/m)[1];
const crateName = `gpui-pre-linux-${linuxVersion}`;

function digest(buffers) {
  return crypto
    .createHash("sha256")
    .update(Buffer.concat(buffers))
    .digest("hex");
}

function patchOf(file) {
  return `diff --git a/${file} b/${file}\n--- a/${file}\n+++ b/${file}\n@@ -1 +1 @@\n-one\n+two\n`;
}

function preparedSdk() {
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "prepare-sdk-"));
  const at = (...parts) => path.join(base, ...parts);
  const put = (file, text, mode = 0o644) => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text, { mode });
  };
  const tools = {
    ...Object.fromEntries(
      Object.entries(process.env).filter(([name]) => !name.startsWith("GIT_")),
    ),
    HOME: at("home"),
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: "/dev/null",
  };
  const run = (command, args, cwd) =>
    execFileSync(command, args, { cwd, env: tools, encoding: "utf8" }).trim();
  const patches = new Map([
    ...sdkPatchNames.map((name, index) => [name, patchOf(`sdk-${index}.txt`)]),
    ...linuxPatchNames.map((name, index) => [
      name,
      patchOf(`linux-${index}.txt`),
    ]),
  ]);
  for (const [name, text] of patches)
    put(at("repo", "desktop", "patches", name), text);
  const apply = (names, cwd) =>
    run(
      "git",
      ["apply", ...names.map((name) => at("repo", "desktop", "patches", name))],
      cwd,
    );
  const patchDigest = (names) =>
    digest(names.map((name) => Buffer.from(patches.get(name)))).slice(0, 12);

  sdkPatchNames.forEach((_, index) =>
    put(at("staging", `sdk-${index}.txt`), "one\n"),
  );
  run("git", ["init", "-q"], at("staging"));
  run("git", ["add", "."], at("staging"));
  run(
    "git",
    [
      "-c",
      "user.name=test",
      "-c",
      "user.email=test@example.com",
      "commit",
      "-q",
      "-m",
      "base",
    ],
    at("staging"),
  );
  const revision = run("git", ["rev-parse", "HEAD"], at("staging"));
  const sdkFolder = at("cache", "voyagershell", "sdk");
  const checkout = path.join(
    sdkFolder,
    `${revision}-${patchDigest(sdkPatchNames)}`,
  );
  fs.mkdirSync(sdkFolder, { recursive: true });
  fs.renameSync(at("staging"), checkout);
  apply(sdkPatchNames, checkout);

  const crateFiles = (folder, content) =>
    linuxPatchNames.forEach((_, index) =>
      put(path.join(folder, crateName, `linux-${index}.txt`), content),
    );
  const pack = (name, content) => {
    crateFiles(at(name), content);
    run("tar", ["-czf", at(`${name}.crate`), "-C", at(name), crateName], base);
    return fs.readFileSync(at(`${name}.crate`));
  };
  const pinned = pack("pinned", "one\n");
  const cached = at(
    "cargo",
    "registry",
    "cache",
    "index",
    `${crateName}.crate`,
  );
  put(cached, pinned);
  const linuxSource = path.join(
    sdkFolder,
    `${crateName}-${patchDigest(linuxPatchNames)}`,
  );
  fs.cpSync(at("pinned", crateName), linuxSource, { recursive: true });
  apply(linuxPatchNames, linuxSource);

  const folder = (name) => path.join(checkout, "crates", name);
  const config =
    '[patch."https://github.com/longbridge/gpui-kit"]\n' +
    [
      ["gpui-base", "base"],
      ["gpui-fps", "fps"],
      ["gpui-kit", "kit"],
      ["gpui-shell", "shell"],
    ]
      .map(
        ([package, name]) =>
          `${package} = { path = ${JSON.stringify(folder(name))} }\n`,
      )
      .join("") +
    `\n[patch.crates-io]\ngpui-pre-linux = { path = ${JSON.stringify(linuxSource)} }\n`;
  const configFile = at("repo", ".cargo", "config.toml");
  put(configFile, config);

  const pin = (name, value) => {
    const pattern = new RegExp(`^(${name} = )"[0-9a-f]+"$`, "m");
    assert.match(script, pattern);
    return (text) => text.replace(pattern, `$1"${value}"`);
  };
  put(
    at("repo", "desktop", "prepare-sdk.py"),
    [pin("REVISION", revision), pin("LINUX_SHA256", digest([pinned]))].reduce(
      (text, replace) => replace(text),
      script,
    ),
  );
  put(
    at("repo", ".github", "workflows", "checks.yml"),
    "env:\n  ZIG_VERSION: 0.0.0\n",
  );
  put(at("bin", "zig"), "#!/bin/sh\necho 0.0.0\n", 0o755);
  put(at("lib", "libxkbcommon.so"), "");
  put(at("lib", "libxkbcommon-x11.so"), "");

  return {
    base,
    cached,
    configFile,
    linuxSource,
    tamperedArchive: () => pack("tampered", "tampered\n"),
    run: (...args) =>
      spawnSync("python3", [at("repo", "desktop", "prepare-sdk.py"), ...args], {
        env: {
          ...tools,
          PATH: `${at("bin")}${path.delimiter}${process.env.PATH}`,
          LIBRARY_PATH: at("lib"),
          XDG_CACHE_HOME: at("cache"),
          CARGO_HOME: at("cargo"),
        },
        encoding: "utf8",
      }),
  };
}

function withSdk(body) {
  const sdk = preparedSdk();
  try {
    body(sdk);
  } finally {
    fs.rmSync(sdk.base, { recursive: true, force: true });
  }
}

test("a prepared SDK from the pinned archive and its generated configuration passes the check", () => {
  withSdk((sdk) => {
    const result = sdk.run("--check");
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /Native SDK ready/);
  });
});

test("an archive whose sha256 differs from the pin is refused", () => {
  withSdk((sdk) => {
    fs.writeFileSync(sdk.cached, sdk.tamperedArchive());
    const result = sdk.run("--check");
    assert.notEqual(result.status, 0);
    assert.match(
      result.stderr,
      /Native Linux source differs from the pinned archive/,
    );
  });
});

test("prepared source that differs from the patched archive is refused, whether a file changed, appeared or vanished", () => {
  const damages = {
    changed: (source) =>
      fs.appendFileSync(path.join(source, "linux-0.txt"), "more\n"),
    appeared: (source) =>
      fs.writeFileSync(path.join(source, "extra.txt"), "x\n"),
    vanished: (source) => fs.rmSync(path.join(source, "linux-0.txt")),
  };
  for (const [name, damage] of Object.entries(damages))
    withSdk((sdk) => {
      damage(sdk.linuxSource);
      const result = sdk.run("--check");
      assert.notEqual(result.status, 0, name);
      assert.match(
        result.stderr,
        /Preserving modified native Linux source/,
        name,
      );
    });
});

test("Cargo configuration that is not the generated one is refused, with or without the check flag", () => {
  for (const args of [["--check"], []])
    withSdk((sdk) => {
      const unrelated = '[build]\nrustflags = ["-C", "target-cpu=native"]\n';
      fs.writeFileSync(sdk.configFile, unrelated);
      const result = sdk.run(...args);
      assert.notEqual(result.status, 0);
      assert.match(result.stderr, /Preserving existing Cargo configuration/);
      assert.equal(fs.readFileSync(sdk.configFile, "utf8"), unrelated);
    });
});
