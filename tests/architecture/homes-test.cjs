const { test } = require("node:test");
const {
  append,
  expectFailure,
  expectPass,
  known,
  rulesOf,
  run,
  scratch,
  write,
} = require("./memory.cjs");

const STATE_WORDS = rulesOf("terminal-state-words-compared-in-one-place");
const STATE_WORDS_HOME = {
  "app/src/core_state.rs":
    'const LIVE: &str = "live";\npub fn live(state: Option<&str>) -> bool {\n    state == Some(LIVE)\n}\n',
};
const WORD_COMPARISON =
  '\nfn planted(state: Option<&str>) -> bool {\n    state == Some("live")\n}\n';
const FINISHED_ARM =
  '\nfn kind(name: &str) -> bool {\n    name == "finished"\n}\n';
const FINISHED_ID =
  'terminal-state-words-compared-in-one-place: "finished" in app/src/activity.rs';

test("comparing terminal state words only in core_state.rs passes", () => {
  const tree = scratch(STATE_WORDS_HOME);
  append(
    tree,
    "app/src/panels.rs",
    `\n#[cfg(test)]\nmod planted {${WORD_COMPARISON}}\n`,
  );
  expectPass(run(tree, { rules: STATE_WORDS }));
});

test("comparing a terminal state or reason word outside core_state.rs fails", () => {
  for (const word of ["live", "finished", "exited", "spawn_pending"]) {
    const tree = scratch(STATE_WORDS_HOME);
    append(tree, "app/src/activity.rs", WORD_COMPARISON.replace("live", word));
    append(tree, "desktop/src/main.rs", WORD_COMPARISON.replace("live", word));
    expectFailure(
      run(tree, { rules: STATE_WORDS }),
      `NEW terminal-state-words-compared-in-one-place: "${word}" in app/src/activity.rs has 1 literals, over the limit of 0`,
      `NEW terminal-state-words-compared-in-one-place: "${word}" in desktop/src/main.rs has 1 literals, over the limit of 0`,
    );
  }
});

test("a recorded finished literal passes and a second one in the same file fails", () => {
  const recorded = known({ id: FINISHED_ID, limit: 1 });
  const tree = scratch(STATE_WORDS_HOME);
  append(tree, "app/src/activity.rs", FINISHED_ARM);
  expectPass(run(tree, { rules: STATE_WORDS, known: recorded }));
  append(tree, "app/src/activity.rs", FINISHED_ARM);
  expectFailure(
    run(tree, { rules: STATE_WORDS, known: recorded }),
    `NEW ${FINISHED_ID} has 2 literals, over its recorded limit of 1`,
  );
});

const SESSION_STOP = rulesOf("session-stopped-only-by-core-end");
const SESSION_STOP_HOME = {
  "app/src/core.rs":
    "pub struct Core;\nimpl Core {\n    pub fn server_stop(&mut self) {}\n    pub(crate) fn end(&mut self, stop: bool) {\n        if stop {\n            self.server_stop();\n        }\n    }\n}\n",
};
const SECOND_STOP =
  "\nfn planted(core: &mut crate::core::Core) {\n    core.server_stop();\n}\n";

test("stopping the Core session only inside Core::end passes", () => {
  const tree = scratch(SESSION_STOP_HOME);
  append(
    tree,
    "app/src/panels.rs",
    `\n#[cfg(test)]\nmod planted {${SECOND_STOP}}\n`,
  );
  write(tree, "app/src/core_session.rs", SECOND_STOP);
  expectPass(run(tree, { rules: SESSION_STOP }));
});

test("a second caller that stops the Core session fails", () => {
  const tree = scratch(SESSION_STOP_HOME);
  append(tree, "app/src/families/voyage_close.rs", SECOND_STOP);
  append(tree, "desktop/src/main.rs", SECOND_STOP);
  expectFailure(
    run(tree, { rules: SESSION_STOP }),
    "NEW session-stopped-only-by-core-end: server_stop in app/src/families/voyage_close.rs has 1 literals, over the limit of 0",
    "NEW session-stopped-only-by-core-end: server_stop in desktop/src/main.rs has 1 literals, over the limit of 0",
  );
});
