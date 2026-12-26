use crate::check::CHECKS;
use crate::declared_invariants;
use crate::journey::Journey;
use anyhow::{Context, Result, bail, ensure};
use globset::{Glob, GlobSetBuilder};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

pub const REGISTRY: &str = "tests/native/features.toml";
pub const TABLE_FILE: &str = ".agents/skills/verify/features/README.md";
pub const AFTER_MERGE_CORE: &[&str] = &[
    "quit-and-restore",
    "workspace",
    "portals",
    "close-and-reopen-voyages",
    "splits-and-arrangements",
    "canvas-updates-by-voyager",
    "vessels-placed-by-agents",
];
const BEGIN: &str = "<!-- features:begin -->";
const END: &str = "<!-- features:end -->";

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Covered,
    None,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub id: String,
    pub name: String,
    pub path: String,
    pub sources: Vec<String>,
    pub journeys: Vec<String>,
    #[serde(default)]
    pub check: Option<String>,
    pub platforms: Vec<String>,
    pub behavior: Status,
    pub performance: Status,
    pub visual: Status,
    pub debug: Status,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    pub feature: Vec<Feature>,
}

pub struct Selection<'a> {
    pub feature: &'a Feature,
}

pub struct AfterMerge {
    pub journeys: Vec<&'static str>,
    pub cases: Vec<(&'static str, String)>,
    pub touched: bool,
}

#[derive(Default)]
struct Declared {
    names: Vec<String>,
    needs: Vec<(String, String)>,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Status::Covered => "covered",
            Status::None => "none",
        }
    }
}

impl Feature {
    fn tiers(&self) -> [Status; 4] {
        [self.behavior, self.performance, self.visual, self.debug]
    }
}

impl Registry {
    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).context("Feature registry")
    }

    pub fn validate(&self, files: &[String], native: &[&str], checks: &[&str]) -> Result<()> {
        let mut problems = Vec::new();
        let mut seen = BTreeSet::new();
        for feature in &self.feature {
            let id = &feature.id;
            if !seen.insert(id.as_str()) {
                problems.push(format!("Duplicate feature id {id}"));
            }
            if feature.name.is_empty() || feature.path.is_empty() || feature.platforms.is_empty() {
                problems.push(format!("{id}: name, path and platforms must be filled in"));
            }
            if feature.sources.is_empty() {
                problems.push(format!("{id}: no product source globs"));
            }
            for pattern in &feature.sources {
                match Glob::new(pattern) {
                    Ok(glob) => {
                        let matcher = glob.compile_matcher();
                        if !files.iter().any(|file| matcher.is_match(file)) {
                            problems.push(format!("{id}: glob {pattern} matches no file"));
                        }
                    }
                    Err(error) => problems.push(format!("{id}: glob {pattern}: {error}")),
                }
            }
            for journey in feature
                .journeys
                .iter()
                .filter(|j| !native.contains(&j.as_str()))
            {
                problems.push(format!("{id}: unknown journey {journey}"));
            }
            match (&feature.check, feature.journeys.is_empty()) {
                (Some(check), false) => problems.push(format!(
                    "{id}: names a journey, so it cannot also take check {check}"
                )),
                (None, true) => problems.push(format!(
                    "{id}: names no journey and no check, so nothing proves it"
                )),
                (Some(check), true) if !checks.contains(&check.as_str()) => {
                    problems.push(format!("{id}: check {check} is not in the check table"));
                }
                _ => {}
            }
            if feature.tiers().contains(&Status::Covered) && feature.journeys.is_empty() {
                problems.push(format!("{id}: a covered tier needs a native journey"));
            }
        }
        for journey in native {
            let covers = |feature: &Feature| feature.journeys.iter().any(|j| j == journey);
            if !self.feature.iter().any(covers) {
                problems.push(format!("journey {journey} covers no feature"));
            }
        }
        ensure!(problems.is_empty(), "{}", problems.join("\n"));
        Ok(())
    }

    pub fn table(&self) -> String {
        let mut table = String::from(
            "| Feature | Behavior | Performance | Visual | Debug | Native journeys | Platforms |\n| --- | --- | --- | --- | --- | --- | --- |\n",
        );
        let list = |items: &[String]| {
            if items.is_empty() {
                "-".to_string()
            } else {
                items.join(", ")
            }
        };
        for feature in &self.feature {
            let [behavior, performance, visual, debug] = feature.tiers().map(Status::label);
            table.push_str(&format!(
                "| {} | {behavior} | {performance} | {visual} | {debug} | {} | {} |\n",
                feature.name,
                list(&feature.journeys),
                list(&feature.platforms),
            ));
        }
        table
    }

    pub fn counts(&self) -> String {
        let tiers = [
            ("behavior", 0),
            ("performance", 1),
            ("visual", 2),
            ("debug", 3),
        ];
        let mut lines = Vec::new();
        for (name, index) in tiers {
            let count = |status| {
                self.feature
                    .iter()
                    .filter(|f| f.tiers()[index] == status)
                    .count()
            };
            lines.push(format!(
                "{name}: covered {}, none {}",
                count(Status::Covered),
                count(Status::None)
            ));
        }
        format!("{} features\n{}", self.feature.len(), lines.join("\n"))
    }

    pub fn select(&self, changed: &[String]) -> Result<Vec<Selection<'_>>> {
        let mut picked = Vec::new();
        for feature in &self.feature {
            let mut set = GlobSetBuilder::new();
            for pattern in &feature.sources {
                set.add(Glob::new(pattern)?);
            }
            let set = set.build()?;
            if changed.iter().any(|file| set.is_match(file)) {
                picked.push(Selection { feature });
            }
        }
        Ok(picked)
    }
}

impl AfterMerge {
    pub fn before_merge(&self) -> &[&'static str] {
        if self.touched { &self.journeys } else { &[] }
    }

    pub fn lines(&self) -> String {
        let mut text = format!("journeys: {}\n", self.journeys.join(","));
        for (journey, case) in &self.cases {
            text.push_str(&format!("case: {journey}/{case}\n"));
        }
        text
    }
}

impl Declared {
    fn parse(text: &str) -> Self {
        let mut declared = Self::default();
        let Some(start) = text.find("cases! {") else {
            return declared;
        };
        for line in text[start..].lines().skip(1) {
            if line.starts_with('}') {
                break;
            }
            let line = line.trim().trim_end_matches([',', ';']);
            if let Some((_, rest)) = line.split_once("=> \"") {
                declared
                    .names
                    .extend(rest.split_once('"').map(|(name, _)| name.to_owned()));
            } else if let Some((later, earlier)) = line.split_once("\" needs \"") {
                declared.needs.push((
                    later.trim_start_matches('"').to_owned(),
                    earlier.trim_end_matches('"').to_owned(),
                ));
            }
        }
        declared
    }

    fn at(root: &Path, revision: &str, source: &str) -> Result<Self> {
        if git(root, &["ls-tree", "--name-only", revision, "--", source])?.is_empty() {
            return Ok(Self::default());
        }
        Ok(Self::parse(&git(
            root,
            &["show", &format!("{revision}:{source}")],
        )?))
    }

    fn needed_by(&self, case: &str) -> BTreeSet<&str> {
        self.needs
            .iter()
            .filter(|(later, _)| later == case)
            .map(|(_, earlier)| earlier.as_str())
            .collect()
    }
}

pub const OUTSIDE_APP: &[&str] = &[
    ".agents/",
    ".claude/",
    ".github/",
    "docs/",
    "experiments/",
    "tests/architecture/",
    "tests/formal/",
    "tests/native/declared-invariants.toml",
    "LICENSE",
];
pub const READ_BY_APP: &[&str] = &["docs/voyager-command.md"];

pub fn app_input(file: &str) -> bool {
    let outside = OUTSIDE_APP.iter().any(|entry| {
        if entry.ends_with('/') {
            file.starts_with(entry)
        } else {
            file == *entry
        }
    }) || (!file.contains('/') && file.ends_with(".md"));
    !outside || READ_BY_APP.contains(&file)
}

pub fn after_merge(root: &Path, registry: &Registry, range: &str) -> Result<AfterMerge> {
    let (base, head) = range
        .split_once("..")
        .filter(|(base, head)| !base.is_empty() && !head.is_empty() && !head.starts_with('.'))
        .with_context(|| format!("--journeys needs a BASE..HEAD range, not {range}"))?;
    let changed: Vec<String> = git(root, &["diff", "--name-only", range])?
        .lines()
        .map(String::from)
        .collect();
    let picked = registry.select(&changed)?;
    let touched: BTreeSet<&str> = picked
        .iter()
        .flat_map(|selection| selection.feature.journeys.iter().map(String::as_str))
        .collect();
    let mut cases = Vec::new();
    for journey in Journey::ALL
        .iter()
        .filter(|journey| changed.iter().any(|file| file == journey.source()))
    {
        let before = Declared::at(root, base, journey.source())?;
        let after = Declared::at(root, head, journey.source())?;
        for name in &after.names {
            if !before.names.contains(name) || before.needed_by(name) != after.needed_by(name) {
                cases.push((journey.name(), name.clone()));
            }
        }
    }
    let edited = |journey: &Journey| changed.iter().any(|file| file == journey.source());
    let journeys = Journey::ALL
        .iter()
        .filter(|journey| {
            AFTER_MERGE_CORE.contains(&journey.name())
                || touched.contains(journey.name())
                || edited(journey)
        })
        .map(|journey| journey.name())
        .collect();
    let touched = changed.iter().any(|file| app_input(file));
    Ok(AfterMerge {
        journeys,
        cases,
        touched,
    })
}

pub fn splice(readme: &str, table: &str) -> Result<String> {
    let begin = readme
        .find(BEGIN)
        .context("README lacks the features:begin marker")?;
    let end = readme
        .find(END)
        .context("README lacks the features:end marker")?;
    ensure!(begin < end, "README markers are out of order");
    Ok(format!(
        "{}{BEGIN}\n{table}{}",
        &readme[..begin],
        &readme[end..]
    ))
}

pub fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .context("git")?;
    ensure!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8(output.stdout)?)
}

pub fn load(root: &Path) -> Result<Registry> {
    let registry = Registry::parse(&std::fs::read_to_string(root.join(REGISTRY))?)?;
    let files: Vec<String> = git(root, &["ls-files"])?
        .lines()
        .map(String::from)
        .collect();
    let checks: Vec<&str> = CHECKS.iter().map(|check| check.id).collect();
    registry.validate(&files, &Journey::names(), &checks)?;
    Ok(registry)
}

pub fn run(args: &[String]) -> Result<i32> {
    let root = git(Path::new("."), &["rev-parse", "--show-toplevel"])?;
    let root = Path::new(root.trim());
    let registry = load(root)?;
    let model = declared_invariants::load(root)?;
    let readme_path = root.join(TABLE_FILE);
    match args {
        [] => {
            print!("{}", registry.table());
            eprintln!("{}", registry.counts());
            eprintln!("{}", model.counts());
        }
        [flag] if flag == "--check" => {
            let readme = std::fs::read_to_string(&readme_path)?;
            if splice(&readme, &registry.table())? != readme {
                bail!("{TABLE_FILE} is stale; run `voyager-verification features --write`");
            }
            println!("{TABLE_FILE} matches {REGISTRY}");
        }
        [flag] if flag == "--write" => {
            let readme = std::fs::read_to_string(&readme_path)?;
            std::fs::write(&readme_path, splice(&readme, &registry.table())?)?;
        }
        [flag, range] if flag == "--changed" => {
            ensure!(!range.starts_with('-'), "Unsupported git range {range}");
            let changed: Vec<String> = git(root, &["diff", "--name-only", range])?
                .lines()
                .map(String::from)
                .collect();
            let picked = registry.select(&changed)?;
            if picked.is_empty() {
                println!("No feature selected by {} changed files", changed.len());
            }
            for Selection { feature } in picked {
                println!("{}\tnative: {}", feature.id, feature.journeys.join(","));
            }
        }
        [flag, range, output] if flag == "--changed" && output == "--journeys" => {
            ensure!(!range.starts_with('-'), "Unsupported git range {range}");
            print!("{}", after_merge(root, &registry, range)?.lines());
        }
        _ => bail!("Usage: features [--check | --write | --changed GIT_RANGE [--journeys]]"),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    const SEED: &str = r#"
[[feature]]
id = "terminal-scrolling"
name = "Terminal scroll"
path = "Wheel through history."
sources = ["desktop/src/terminal_scroll.rs"]
journeys = ["terminal-scrolling-and-exit"]
platforms = ["linux"]
behavior = "covered"
performance = "none"
visual = "none"
debug = "covered"

[[feature]]
id = "clipboard"
name = "Clipboard"
path = "Copy text out of a terminal."
sources = ["desktop/src/text.rs"]
journeys = []
check = "verifier-tests"
platforms = ["linux"]
behavior = "none"
performance = "none"
visual = "none"
debug = "none"
"#;

    fn files() -> Vec<String> {
        [
            "desktop/src/terminal_scroll.rs",
            "desktop/src/text.rs",
            "docs/a.md",
        ]
        .map(String::from)
        .to_vec()
    }

    fn check(text: &str) -> Result<()> {
        Registry::parse(text)?.validate(
            &files(),
            &["terminal-scrolling-and-exit"],
            &["verifier-tests"],
        )
    }

    fn failure(text: &str) -> String {
        format!("{:#}", check(text).unwrap_err())
    }

    #[test]
    fn seed_registry_is_valid() {
        check(SEED).unwrap();
    }

    #[test]
    fn unknown_journey_fails() {
        let bad = SEED.replacen(
            "journeys = [\"terminal-scrolling-and-exit\"]",
            "journeys = [\"terminal-scrolling-and-exit\", \"imaginary\"]",
            1,
        );
        assert!(failure(&bad).contains("imaginary"));
    }

    #[test]
    fn a_journey_that_covers_no_feature_fails() {
        let bad = SEED.replacen(
            "journeys = [\"terminal-scrolling-and-exit\"]",
            "journeys = []\ncheck = \"verifier-tests\"",
            1,
        );
        let bad = bad.replacen("behavior = \"covered\"", "behavior = \"none\"", 1);
        let bad = bad.replacen("debug = \"covered\"", "debug = \"none\"", 1);
        assert_eq!(
            failure(&bad),
            "journey terminal-scrolling-and-exit covers no feature"
        );
    }

    #[test]
    fn dead_glob_fails() {
        let bad = SEED.replacen("desktop/src/text.rs", "desktop/src/nothing_*.rs", 1);
        assert!(failure(&bad).contains("nothing_*.rs"));
    }

    #[test]
    fn duplicate_id_fails() {
        let bad = SEED.replacen("id = \"clipboard\"", "id = \"terminal-scrolling\"", 1);
        assert!(failure(&bad).contains("Duplicate feature id terminal-scrolling"));
    }

    #[test]
    fn covered_tier_without_journey_fails() {
        let bad = SEED.replacen("behavior = \"none\"", "behavior = \"covered\"", 1);
        assert!(failure(&bad).contains("clipboard"));
    }

    #[test]
    fn unknown_field_fails() {
        let bad = SEED.replacen("name = \"Clipboard\"", "name = \"Clipboard\"\nbogus = 1", 1);
        assert!(failure(&bad).contains("bogus"));
    }

    #[test]
    fn a_feature_with_a_journey_and_a_check_fails() {
        let bad = SEED.replacen(
            "journeys = []\ncheck",
            "journeys = [\"terminal-scrolling-and-exit\"]\ncheck",
            1,
        );
        assert_eq!(
            failure(&bad),
            "clipboard: names a journey, so it cannot also take check verifier-tests"
        );
    }

    #[test]
    fn a_feature_with_no_journey_and_no_check_fails() {
        let bad = SEED.replacen("check = \"verifier-tests\"\n", "", 1);
        assert_eq!(
            failure(&bad),
            "clipboard: names no journey and no check, so nothing proves it"
        );
    }

    #[test]
    fn an_unknown_check_fails() {
        let bad = SEED.replacen("verifier-tests", "imaginary-check", 1);
        assert_eq!(
            failure(&bad),
            "clipboard: check imaginary-check is not in the check table"
        );
    }

    #[test]
    fn a_missing_field_fails() {
        let bad = SEED.replacen("debug = \"covered\"\n", "", 1);
        assert!(failure(&bad).contains("missing field `debug`"));
    }

    #[test]
    fn a_tier_other_than_covered_or_none_fails() {
        let bad = SEED.replacen("visual = \"none\"", "visual = \"partial\"", 1);
        assert!(failure(&bad).contains("partial"));
    }

    #[test]
    fn table_lists_every_feature_with_status() {
        let table = Registry::parse(SEED).unwrap().table();
        assert!(table.contains("| Terminal scroll | covered | none | none | covered |"));
        assert!(table.contains("| Clipboard | none | none | none | none |"));
    }

    fn readme(table: &str) -> String {
        format!("Intro\n\n{BEGIN}\n{table}{END}\n\nOutro\n")
    }

    #[test]
    fn stale_table_fails_and_fresh_passes() {
        let registry = Registry::parse(SEED).unwrap();
        let fresh = splice(&readme("old\n"), &registry.table()).unwrap();
        assert_eq!(splice(&fresh, &registry.table()).unwrap(), fresh);
        let stale = fresh.replace("| Clipboard | none", "| Clipboard | covered");
        assert_ne!(splice(&stale, &registry.table()).unwrap(), stale);
        assert!(splice("no markers", &registry.table()).is_err());
    }

    #[test]
    fn scroll_source_selects_terminal_scrolling() {
        let registry = Registry::parse(SEED).unwrap();
        let picked = registry
            .select(&["desktop/src/terminal_scroll.rs".to_string()])
            .unwrap();
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].feature.id, "terminal-scrolling");
        assert_eq!(picked[0].feature.journeys, ["terminal-scrolling-and-exit"]);
    }

    #[test]
    fn docs_only_diff_selects_nothing() {
        let registry = Registry::parse(SEED).unwrap();
        assert!(
            registry
                .select(&["docs/a.md".to_string()])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn committed_registry_validates_and_table_is_current() {
        assert_eq!(run(&["--check".to_string()]).unwrap(), 0);
    }

    struct Repo {
        folder: Scratch,
    }

    impl Repo {
        fn new() -> Self {
            let folder = Scratch::new("features").unwrap();
            git(folder.path(), &["init", "-q"]).unwrap();
            Self { folder }
        }

        fn commit(&self, files: &[(&str, &str)]) -> String {
            for (path, text) in files {
                let file = self.folder.path().join(path);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, text).unwrap();
            }
            git(self.folder.path(), &["add", "-A"]).unwrap();
            git(
                self.folder.path(),
                &[
                    "-c",
                    "user.name=test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    "step",
                ],
            )
            .unwrap();
            git(self.folder.path(), &["rev-parse", "HEAD"])
                .unwrap()
                .trim()
                .to_owned()
        }

        fn after_merge(&self, base: &str, head: &str) -> AfterMerge {
            let registry = Registry::parse(SEED).unwrap();
            after_merge(self.folder.path(), &registry, &format!("{base}..{head}")).unwrap()
        }
    }

    const SCROLLING: &str = "tests/native/src/journey/scrolling.rs";

    const TWO_CASES: &str = r#"cases! {
    First => "first",
    Second => "second";
    "second" needs "first",
}
"#;

    fn core() -> Vec<&'static str> {
        Journey::ALL
            .iter()
            .map(|journey| journey.name())
            .filter(|name| AFTER_MERGE_CORE.contains(name))
            .collect()
    }

    #[test]
    fn a_range_touching_a_features_code_names_its_journey() {
        let repo = Repo::new();
        let base = repo.commit(&[("desktop/src/terminal_scroll.rs", "a\n")]);
        let head = repo.commit(&[("desktop/src/terminal_scroll.rs", "b\n")]);
        let selected = repo.after_merge(&base, &head);
        assert!(
            selected.journeys.contains(&"terminal-scrolling-and-exit"),
            "{}",
            selected.lines()
        );
        assert_eq!(selected.journeys.len(), core().len() + 1);
        assert!(selected.cases.is_empty(), "{}", selected.lines());
    }

    #[test]
    fn a_range_touching_a_feature_needs_the_after_merge_list_before_merge() {
        let repo = Repo::new();
        let base = repo.commit(&[("desktop/src/terminal_scroll.rs", "a\n")]);
        let head = repo.commit(&[("desktop/src/terminal_scroll.rs", "b\n")]);
        let selected = repo.after_merge(&base, &head);
        assert_eq!(selected.before_merge(), selected.journeys.as_slice());
    }

    #[test]
    fn a_range_touching_app_code_outside_every_journey_feature_needs_the_core_set() {
        let repo = Repo::new();
        let base = repo.commit(&[("app/src/core_reader.rs", "a\n")]);
        let head = repo.commit(&[("app/src/core_reader.rs", "b\n")]);
        assert_eq!(repo.after_merge(&base, &head).before_merge(), core());
    }

    #[test]
    fn only_paths_outside_the_app_need_no_journey() {
        for file in [
            "docs/workspace.md",
            "README.md",
            ".github/workflows/checks.yml",
            "tests/architecture/gate.cjs",
            "tests/native/declared-invariants.toml",
        ] {
            assert!(!app_input(file), "{file}");
        }
        for file in [
            "app/src/core_reader.rs",
            "Cargo.lock",
            "desktop/patches/gpui-linux-mailbox.patch",
            "tests/native/src/native.rs",
            "tests/native/src/declared_invariants.rs",
            "tests/native/declared-invariants.toml.orig",
            "docs/voyager-command.md",
            "app/README.md",
        ] {
            assert!(app_input(file), "{file}");
        }
    }

    #[test]
    fn a_range_adding_a_case_prints_its_case_line() {
        let repo = Repo::new();
        let base = repo.commit(&[(SCROLLING, TWO_CASES)]);
        let head = repo.commit(&[(
            SCROLLING,
            r#"cases! {
    First => "first",
    Second => "second",
    Third => "third";
    "second" needs "first",
}
"#,
        )]);
        let lines = repo.after_merge(&base, &head).lines();
        assert!(
            lines.contains("case: terminal-scrolling-and-exit/third\n"),
            "{lines}"
        );
        assert!(!lines.contains("/second"), "{lines}");
    }

    #[test]
    fn a_range_changing_only_a_journey_file_puts_that_journey_on_the_journeys_line() {
        let repo = Repo::new();
        let base = repo.commit(&[(SCROLLING, TWO_CASES)]);
        let head = repo.commit(&[(
            SCROLLING,
            r#"cases! {
    First => "first",
    Second => "second",
    Third => "third";
    "second" needs "first",
}
"#,
        )]);
        let selected = repo.after_merge(&base, &head);
        assert!(!AFTER_MERGE_CORE.contains(&"terminal-scrolling-and-exit"));
        assert!(
            selected.journeys.contains(&"terminal-scrolling-and-exit"),
            "{}",
            selected.lines()
        );
    }

    #[test]
    fn a_range_changing_only_an_assertion_puts_the_journey_on_the_journeys_line_with_no_case_line()
    {
        let repo = Repo::new();
        let base = repo.commit(&[(
            SCROLLING,
            &format!("{TWO_CASES}fn check() {{ assert!(true); }}\n"),
        )]);
        let head = repo.commit(&[(
            SCROLLING,
            &format!("{TWO_CASES}fn check() {{ assert!(!false); }}\n"),
        )]);
        let selected = repo.after_merge(&base, &head);
        assert!(
            selected.journeys.contains(&"terminal-scrolling-and-exit"),
            "{}",
            selected.lines()
        );
        assert!(selected.cases.is_empty(), "{}", selected.lines());
    }

    #[test]
    fn a_case_whose_needs_changed_prints_its_case_line() {
        let repo = Repo::new();
        let base = repo.commit(&[(SCROLLING, TWO_CASES)]);
        let head = repo.commit(&[(
            SCROLLING,
            r#"cases! {
    First => "first",
    Second => "second",
}
"#,
        )]);
        let selected = repo.after_merge(&base, &head);
        assert_eq!(
            selected.cases,
            [("terminal-scrolling-and-exit", "second".to_owned())],
            "{}",
            selected.lines()
        );
    }

    #[test]
    fn a_docs_only_range_names_only_the_core_set() {
        let repo = Repo::new();
        let base = repo.commit(&[("docs/a.md", "a\n")]);
        let head = repo.commit(&[("docs/a.md", "b\n")]);
        let selected = repo.after_merge(&base, &head);
        assert_eq!(selected.journeys, core());
        assert!(selected.before_merge().is_empty());
        assert_eq!(
            selected.lines(),
            format!("journeys: {}\n", core().join(","))
        );
    }

    #[test]
    fn a_range_without_two_ends_is_refused() {
        let repo = Repo::new();
        let head = repo.commit(&[("docs/a.md", "a\n")]);
        let registry = Registry::parse(SEED).unwrap();
        assert!(after_merge(repo.folder.path(), &registry, &head).is_err());
    }

    #[test]
    fn every_core_journey_is_a_native_journey() {
        assert_eq!(core().len(), AFTER_MERGE_CORE.len());
    }

    #[test]
    fn every_journey_file_parses_to_its_compiled_cases_and_needs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for journey in Journey::ALL {
            let text = std::fs::read_to_string(root.join(journey.source())).unwrap();
            let declared = Declared::parse(&text);
            assert_eq!(declared.names, journey.cases(), "{}", journey.source());
            let needs: Vec<(&str, &str)> = declared
                .needs
                .iter()
                .map(|(later, earlier)| (later.as_str(), earlier.as_str()))
                .collect();
            assert_eq!(needs, journey.needs(), "{}", journey.source());
        }
    }
}
