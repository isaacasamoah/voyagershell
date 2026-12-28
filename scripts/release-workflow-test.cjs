const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");

const WORKFLOWS = path.join(__dirname, "..", ".github", "workflows");
const release = fs.readFileSync(path.join(WORKFLOWS, "release.yml"), "utf8");
const checks = fs.readFileSync(path.join(WORKFLOWS, "checks.yml"), "utf8");
const tagRelease = fs.readFileSync(
  path.join(WORKFLOWS, "tag-release.yml"),
  "utf8",
);

function setting(text, name) {
  return new RegExp(`^  ${name}: (.+)$`, "m").exec(text)?.[1];
}

function job(text, name) {
  const start = text.indexOf(`\n  ${name}:\n`);
  assert.notStrictEqual(start, -1, `job ${name}`);
  const rest = text.slice(start + 1);
  const next = rest.slice(1).search(/\n  [a-z-]+:\n/);
  return next === -1 ? rest : rest.slice(0, next + 1);
}

test("the release build uses the toolchain and Zig that checks uses", () => {
  for (const name of ["RUST_TOOLCHAIN", "ZIG_VERSION"]) {
    assert.ok(setting(release, name), name);
    assert.strictEqual(setting(release, name), setting(checks, name), name);
  }
  assert.ok(release.includes("xargs -a .github/native-apt-packages.txt"));
  assert.ok(release.includes("desktop/prepare-sdk"));
});

test("the release build gets the package Zig would take from codeberg.org from another host, before Cargo runs", () => {
  const build = job(release, "build");
  const prepare = build.indexOf("- run: desktop/prepare-sdk\n");
  assert.ok(prepare !== -1 && prepare < build.indexOf("run: cargo build"));
  const read = (file) =>
    fs.readFileSync(path.join(__dirname, "..", "desktop", file), "utf8");
  const pin =
    /zig_package: ZigPackage \{\s+url: "git\+https:\/\/([^/]+)\/\S+#[0-9a-f]{40}",\s+hash: "aro-[\w.-]+",/.exec(
      read("sdk/src/lib.rs"),
    );
  assert.ok(
    pin,
    "desktop/sdk pins no aro package by git commit. Zig 0.17 caches one fetched as an archive a folder too deep, and the build then refuses it",
  );
  assert.notStrictEqual(pin[1], "codeberg.org");
  assert.match(read("sdk/src/lib.rs"), /self\.fetch_zig_package\(\)\?/);
  assert.match(
    read("Cargo.toml"),
    /^libghostty-vt = .*rev = "83634421c232385f9fd7c61f454961341453d661"/m,
    "libghostty-vt moved: pin the aro package its Zig build names now, then update this revision",
  );
});

const REHEARSAL_PATHS = [
  ".github/workflows/release.yml",
  "scripts/package",
  "scripts/package-test.cjs",
  "scripts/notices.cjs",
  "scripts/notices.hbs",
  "scripts/notices-test.cjs",
  "scripts/notices-inventory.json",
  "about.toml",
  "THIRD-PARTY-NOTICES",
  "app/skills/LICENSE-pstack",
  "scripts/release-data.cjs",
  "scripts/release-data-test.cjs",
  "scripts/install-test.cjs",
  "scripts/release-workflow-test.cjs",
  "distribution/install.sh",
  "distribution/core-version",
  "CHANGELOG.md",
];

function condition(text, name) {
  const found = /^ {4}if: (.+)$/m.exec(job(text, name));
  return found ? found[1].trim() : null;
}

function runs(expression, context) {
  if (expression === null) {
    return true;
  }
  return expression.split(" && ").every((term) => {
    const parts = /^github\.(event_name|ref_type) == '([a-z_]+)'$/.exec(term);
    assert.ok(parts, `condition term the test cannot read: ${term}`);
    return context[parts[1]] === parts[2];
  });
}

test("a tag push, a pull request that touches the release files, a manual run or a call with a tag starts it, and nothing else", () => {
  const on = /^on:\n([\s\S]*?)\n\n/m.exec(release)[1];
  assert.strictEqual(
    on,
    [
      "  push:",
      '    tags: ["v*"]',
      "  pull_request:",
      "    paths:",
      ...REHEARSAL_PATHS.map((file) => `      - ${file}`),
      "  workflow_dispatch:",
      "  workflow_call:",
      "    inputs:",
      "      tag:",
      "        type: string",
      "        required: true",
    ].join("\n"),
  );
  for (const file of REHEARSAL_PATHS) {
    assert.ok(fs.existsSync(path.join(__dirname, "..", file)), file);
  }
});

test("a pull request or a manual run builds and stops there, and a push, by tag or by a call, goes through the gates to publish", () => {
  const contexts = {
    pullRequest: { event_name: "pull_request", ref_type: "branch" },
    manual: { event_name: "workflow_dispatch", ref_type: "branch" },
    tagPush: { event_name: "push", ref_type: "tag" },
    calledByTagRelease: { event_name: "push", ref_type: "branch" },
  };
  for (const [name, context] of Object.entries(contexts)) {
    const push = context.event_name === "push";
    assert.ok(runs(condition(release, "build"), context), `build on ${name}`);
    assert.strictEqual(
      runs(condition(release, "gates"), context),
      push,
      `gates on ${name}`,
    );
    assert.strictEqual(
      runs(condition(release, "publish"), context),
      push,
      `publish on ${name}`,
    );
  }
});

test("the release environment and write access belong to publish alone and no condition can bypass its tag test", () => {
  const publish = job(release, "publish");
  assert.match(publish, /environment: release\n/);
  const others = release.replace(publish, "");
  assert.doesNotMatch(others, /^ {4}environment:/m);
  assert.doesNotMatch(others, /contents: write/);
  assert.doesNotMatch(
    release,
    /always\(\)|cancelled\(\)|failure\(\)|success\(\)/,
  );
  assert.doesNotMatch(release, /pull_request_target/);
  assert.doesNotMatch(job(release, "build"), /gh release|environment/);
});

test("a run is never cancelled", () => {
  assert.match(
    release,
    /concurrency:\n {2}group: release-\$\{\{ inputs.tag \|\| github.ref \}\}\n {2}cancel-in-progress: false/,
  );
});

test("the build runs on Ubuntu 22.04 and builds the release the way the marker needs", () => {
  const build = job(release, "build");
  assert.match(build, /runs-on: ubuntu-22.04\n/);
  assert.match(build, /VOYAGER_RELEASE: "1"/);
  assert.match(build, /cargo build --release --locked /);
  assert.match(build, /--bin voyager-shell --bin voyager/);
  assert.match(build, /target\/release\/voyager-shell --version/);
  assert.match(build, /Version matches the tag/);
});

test("the tag a release names comes from the call or the pushed tag, and the build, the version check and the publish read only that", () => {
  assert.match(
    release,
    /RELEASE_TAG: \$\{\{ inputs.tag \|\| \(github.ref_type == 'tag' && github.ref_name \|\| ''\) \}\}/,
  );
  assert.doesNotMatch(release, /GITHUB_REF_NAME/);
  assert.match(
    job(release, "build"),
    /if: env.RELEASE_TAG != ''\n {8}run: \|[\s\S]*\[ "v\$have" = "\$RELEASE_TAG" \]/,
  );
  const publish = job(release, "publish");
  assert.match(publish, /gh release create "\$RELEASE_TAG" .*--verify-tag/);
  assert.match(publish, /gh release upload "\$RELEASE_TAG" /);
  assert.match(publish, /gh release edit "\$RELEASE_TAG" /);
});

test("publish needs the build and the gates, runs in the release environment and only for a push", () => {
  const publish = job(release, "publish");
  assert.match(publish, /needs: \[build, gates, attest\]/);
  assert.match(publish, /environment: release\n/);
  assert.match(publish, /if: github.event_name == 'push'\n/);
  assert.match(publish, /contents: write/);
  const others = release.replace(publish, "");
  assert.doesNotMatch(others, /contents: write/);
});

test("the release is not visible until latest.json is uploaded last", () => {
  const publish = job(release, "publish");
  const create = publish.indexOf("gh release create");
  const upload = publish.indexOf("gh release upload");
  const open = publish.indexOf("--draft=false");
  assert.ok(create !== -1 && create < upload && upload < open);
  assert.match(publish.slice(create, upload), /--draft/);
  assert.match(
    publish.slice(create, upload),
    /voyagershell-linux-x86_64.tar.gz dist\/install.sh/,
  );
  assert.ok(!publish.slice(create, upload).includes("latest.json"));
  assert.match(publish.slice(upload, open), /dist\/latest.json/);
});

test("the gates job runs release-ci verify on the commit with the reads it needs", () => {
  const gates = job(release, "gates");
  assert.match(gates, /uses: actions\/checkout@/);
  assert.match(gates, /GH_TOKEN: \$\{\{ github.token \}\}/);
  assert.match(gates, /run: scripts\/release-ci verify\n/);
  for (const read of ["contents", "actions", "statuses", "pull-requests"]) {
    assert.match(gates, new RegExp(`${read}: read\n`), read);
  }
  assert.doesNotMatch(gates, /write/);
});

test("a rehearsal needs no journeys/full, because the build never waits on the gates and nothing outside them reads it", () => {
  const build = job(release, "build");
  assert.doesNotMatch(build, /^ {4}(needs|if):/m);
  const others = release.replace(job(release, "gates"), "");
  assert.doesNotMatch(others, /release-ci|journeys/);
});

test("every action is pinned to a commit and no secret is read", () => {
  for (const text of [release, tagRelease]) {
    for (const line of text
      .split("\n")
      .filter((entry) => /^\s*(- )?uses: [^.]/.test(entry))) {
      assert.match(line, /uses: [\w./-]+@[0-9a-f]{40} # /, line);
    }
    assert.doesNotMatch(text, /secrets\./);
    assert.doesNotMatch(text, /triggering_actor/);
  }
});

test("a manual run on a branch builds and uploads an artifact but cannot publish", () => {
  const build = job(release, "build");
  assert.doesNotMatch(build, /if: github.event_name/);
  assert.match(build, /upload-artifact/);
  assert.match(build, /name: voyagershell-dist/);
  assert.doesNotMatch(build, /gh release/);
});

test("a push to main that changes Cargo.toml starts the tag job and nothing else does", () => {
  const on = /^on:\n([\s\S]*?)\n\n/m.exec(tagRelease)[1];
  assert.strictEqual(
    on,
    [
      "  push:",
      "    branches: [main]",
      "    paths:",
      "      - Cargo.toml",
    ].join("\n"),
  );
});

test("the tag job hands the commit's old and new version to release-ci tag and passes on the tag it made", () => {
  const tag = job(tagRelease, "tag");
  assert.match(tag, /BEFORE: \$\{\{ github.event.before \}\}/);
  assert.match(tag, /GH_TOKEN: \$\{\{ github.token \}\}/);
  assert.match(tag, /id: tag\n/);
  assert.match(tag, /run: scripts\/release-ci tag "\$BEFORE"\n/);
  assert.match(tag, /tag: \$\{\{ steps.tag.outputs.tag \}\}/);
  assert.match(tag, /fetch-depth: 2/);
  assert.match(tag, /persist-credentials: false/);
});

test("a tag made with the workflow token cannot start release.yml, so the tag job calls it with the tag", () => {
  const call = job(tagRelease, "release");
  assert.match(call, /needs: tag\n/);
  assert.match(call, /if: needs.tag.outputs.tag != ''\n/);
  assert.match(call, /uses: .\/.github\/workflows\/release.yml\n/);
  assert.match(call, /with:\n {6}tag: \$\{\{ needs.tag.outputs.tag \}\}/);
  assert.doesNotMatch(tagRelease, /workflow_dispatch|repository_dispatch/);
  assert.doesNotMatch(tagRelease, /gh release|environment:/);
});

test("write access in the tag workflow belongs to the tag job and the call that publishes, and covers what release.yml reads", () => {
  assert.match(tagRelease, /^permissions:\n {2}contents: read\n/m);
  const tag = job(tagRelease, "tag");
  const call = job(tagRelease, "release");
  for (const text of [tag, call]) {
    for (const permission of [
      "contents: write",
      "actions: read",
      "statuses: read",
      "pull-requests: read",
    ]) {
      assert.ok(text.includes(permission), permission);
    }
  }
  assert.doesNotMatch(tagRelease.replace(tag, "").replace(call, ""), /write/);
});

test("the call grants every permission a release.yml job asks for, because a called job cannot hold more than its caller", () => {
  const call = job(tagRelease, "release");
  const levels = { none: 0, read: 1, write: 2 };
  const granted = (text, name) =>
    levels[
      new RegExp(`^ {6}${name}: (read|write)$`, "m").exec(text)?.[1] ?? "none"
    ];
  for (const name of ["build", "attest", "gates", "publish"]) {
    const asks = [
      ...job(release, name).matchAll(/^ {6}([a-z-]+): (read|write)$/gm),
    ];
    for (const [, permission, level] of asks) {
      assert.ok(
        granted(call, permission) >= levels[level],
        `${name} asks for ${permission}: ${level}`,
      );
    }
  }
});

test("the archive is attested after the build, verified, and checked again before it is published", () => {
  const attest = job(release, "attest");
  assert.match(attest, /needs: build\n/);
  assert.doesNotMatch(attest, /^ {4}if:/m);
  assert.match(attest, /id-token: write\n/);
  assert.match(attest, /attestations: write\n/);
  assert.match(
    attest,
    /uses: actions\/attest-build-provenance@[0-9a-f]{40} # v\d[\s\S]*subject-path: dist\/voyagershell-linux-x86_64.tar.gz\n/,
  );
  const verify =
    /gh attestation verify dist\/voyagershell-linux-x86_64.tar.gz -R "\$GITHUB_REPOSITORY"/;
  assert.match(attest, verify);
  assert.ok(
    attest.indexOf("attest-build-provenance") <
      attest.indexOf("gh attestation verify"),
  );
  const publish = job(release, "publish");
  assert.match(publish, verify);
  assert.ok(
    publish.indexOf("gh attestation verify") <
      publish.indexOf("gh release create"),
  );
  assert.doesNotMatch(
    release.replace(attest, ""),
    /id-token: write|attestations: write/,
  );
});

test("the release carries a manifest.json that lists the archive and install.sh with their sha256", () => {
  const manifest =
    /node scripts\/release-data.cjs assets \\\n(?:.*\\\n)*\s+dist\/voyagershell-linux-x86_64.tar.gz dist\/install.sh > dist\/manifest.json/;
  assert.match(job(release, "build"), manifest);
  assert.match(
    job(release, "publish"),
    /gh release create .*\\\n.*\\\n\s+dist\/voyagershell-linux-x86_64.tar.gz dist\/install.sh dist\/manifest.json\n/,
  );
});

test("a tag job is never cancelled and two commits never share one", () => {
  assert.match(
    tagRelease,
    /concurrency:\n {2}group: tag-release-\$\{\{ github.sha \}\}\n {2}cancel-in-progress: false/,
  );
});
