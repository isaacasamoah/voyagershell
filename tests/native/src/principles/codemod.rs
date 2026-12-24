use super::{Declared, Link, rust_files, source};
use crate::journey::Journey;
use anyhow::{Context, Result, ensure};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;
use voyager_principles::Principle;

const IMPORT: &str = "use voyager_principles::serves;";
const LINE_WIDTH: usize = 100;
const CALL_WIDTH: usize = 60;
const CASES_OPEN: &str = "cases! {";

pub type CaseServes = BTreeMap<String, BTreeSet<Principle>>;
pub type TestServes = BTreeMap<Principle, BTreeSet<String>>;

#[derive(Debug, Default)]
pub struct Plan {
    pub cases: BTreeMap<Journey, CaseServes>,
    pub tests: BTreeMap<String, TestServes>,
    pub rules: BTreeMap<String, Principle>,
    pub unplaced: Vec<String>,
}

impl Plan {
    pub fn of(declared: &Declared) -> Self {
        let mut plan = Self {
            unplaced: declared.unplaced.clone(),
            ..Self::default()
        };
        let mut gates: BTreeMap<&str, BTreeSet<Principle>> = BTreeMap::new();
        for (principle, links) in &declared.links.0 {
            for link in links {
                match link {
                    Link::Journey { journey, case } => {
                        plan.cases
                            .entry(*journey)
                            .or_default()
                            .entry(case.clone())
                            .or_default()
                            .insert(*principle);
                    }
                    Link::Test { path, name } => {
                        plan.tests
                            .entry(path.clone())
                            .or_default()
                            .entry(*principle)
                            .or_default()
                            .insert(name.clone());
                    }
                    Link::Gate(id) => {
                        gates.entry(id).or_default().insert(*principle);
                    }
                }
            }
        }
        for (id, principles) in gates {
            match principles.into_iter().collect::<Vec<_>>().as_slice() {
                [only] => {
                    plan.rules.insert(id.to_owned(), *only);
                }
                several => plan.unplaced.push(format!(
                    "gate:{id}, which serves {}, and a rule names one principle",
                    several
                        .iter()
                        .copied()
                        .map(Principle::id)
                        .collect::<Vec<_>>()
                        .join(" and ")
                )),
            }
        }
        plan
    }

    pub fn tests_served(&self) -> usize {
        self.tests
            .values()
            .map(|served| served.values().flatten().collect::<BTreeSet<_>>().len())
            .sum()
    }

    pub fn cases_served(&self) -> usize {
        self.cases
            .values()
            .flat_map(BTreeMap::values)
            .filter(|principles| !principles.is_empty())
            .count()
    }
}

pub fn rewrite_cases(text: &str, wanted: &CaseServes) -> Result<String> {
    let open = text
        .find(CASES_OPEN)
        .context("The journey declares no cases! block")?
        + CASES_OPEN.len();
    let mut out = text[..open].to_owned();
    let mut inside = true;
    for line in text[open..].split_inclusive('\n') {
        inside = inside && !line.starts_with('}');
        if inside {
            out.push_str(&case_line(line, wanted));
        } else {
            out.push_str(line);
        }
    }
    Ok(out)
}

fn case_line(line: &str, wanted: &CaseServes) -> String {
    let Some((left, rest)) = line.split_once("=> \"") else {
        return line.to_owned();
    };
    let Some((name, after)) = rest.split_once('"') else {
        return line.to_owned();
    };
    let indent = &line[..line.len() - line.trim_start().len()];
    let Some(variant) = left.split_whitespace().next() else {
        return line.to_owned();
    };
    let serves = match wanted.get(name) {
        Some(principles) if !principles.is_empty() => {
            let named: Vec<String> = principles
                .iter()
                .map(|principle| format!("Principle::{principle:?}"))
                .collect();
            format!(" serves {}", named.join(" | "))
        }
        _ => String::new(),
    };
    format!("{indent}{variant}{serves} => \"{name}\"{after}")
}

pub fn rewrite_rules(yaml: &str, wanted: &BTreeMap<String, Principle>) -> String {
    let mut out = String::with_capacity(yaml.len());
    let mut named = false;
    for line in yaml.split_inclusive('\n') {
        if let Some(id) = line.strip_prefix("  - id:") {
            out.push_str(line);
            let id = id.trim().trim_matches(['\'', '"']);
            named = wanted.contains_key(id);
            if let Some(principle) = wanted.get(id) {
                let _ = writeln!(out, "    principle: {}", principle.id());
            }
        } else if !(named && line.starts_with("    principle:")) {
            out.push_str(line);
        }
    }
    out
}

#[derive(Clone, Copy)]
enum Removed {
    Statement,
    Import,
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |index| index + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |index| at + index + 1)
}

fn previous_line(text: &str, start: usize) -> Option<(usize, &str)> {
    let before = start.checked_sub(1)?;
    let begin = line_start(text, before);
    Some((begin, &text[begin..start]))
}

fn remove(text: &str, mut ranges: Vec<(usize, usize, Removed)>) -> String {
    ranges.sort_by_key(|range| Reverse(range.0));
    let mut text = text.to_owned();
    for (start, end, kind) in ranges {
        let begin = line_start(&text, start);
        let finish = line_end(&text, end);
        if !(text[begin..start].trim().is_empty() && text[end..finish].trim().is_empty()) {
            text.replace_range(start..end, "");
            continue;
        }
        text.replace_range(begin..finish, "");
        let next = text[begin..].lines().next();
        match (kind, previous_line(&text, begin)) {
            (Removed::Statement, Some((before, line)))
                if line.trim().is_empty()
                    && next.is_none_or(|next| {
                        next.trim().is_empty() || next.trim_start().starts_with('}')
                    }) =>
            {
                text.replace_range(before..begin, "");
            }
            (Removed::Import, before)
                if before.is_none_or(|(_, line)| {
                    line.trim().is_empty() || line.trim_end().ends_with('{')
                }) && next.is_some_and(|next| next.trim().is_empty()) =>
            {
                let blank = line_end(&text, begin);
                text.replace_range(begin..blank, "");
            }
            _ => {}
        }
    }
    text
}

type Homes<'a> = BTreeMap<usize, BTreeMap<Principle, BTreeSet<&'a str>>>;

fn homes<'a>(layout: &source::Layout, wanted: &'a TestServes) -> (Homes<'a>, Vec<String>) {
    let mut homes: Homes = BTreeMap::new();
    let mut unplaced = Vec::new();
    for (principle, names) in wanted {
        for name in names {
            let modules: BTreeSet<usize> = layout
                .functions
                .iter()
                .filter(|function| function.name == *name)
                .map(|function| function.module)
                .collect();
            if modules.is_empty() {
                unplaced.push(format!("{principle} {name}, which is no module-level fn"));
            }
            for module in modules {
                homes
                    .entry(module)
                    .or_default()
                    .entry(*principle)
                    .or_default()
                    .insert(name);
            }
        }
    }
    (homes, unplaced)
}

fn statement(indent: &str, principle: Principle, names: &BTreeSet<&str>) -> String {
    let names: Vec<&str> = names.iter().copied().collect();
    let arguments = format!("Principle::{principle:?}, {}", names.join(", "));
    let single = format!("{indent}serves!({arguments});\n");
    if arguments.len() <= CALL_WIDTH && single.trim_end().len() <= LINE_WIDTH {
        return single;
    }
    let inner = format!("{indent}    ");
    let mut out = format!("{indent}serves!(\n{inner}Principle::{principle:?},\n");
    for (index, name) in names.iter().enumerate() {
        let comma = if index + 1 < names.len() { "," } else { "" };
        let _ = writeln!(out, "{inner}{name}{comma}");
    }
    let _ = writeln!(out, "{indent});");
    out
}

fn leading_whitespace(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

pub fn rewrite_tests(text: &str, wanted: &TestServes) -> (String, Vec<String>) {
    let layout = source::scan(text);
    let (homes, mut unplaced) = homes(&layout, wanted);
    let mut removals: Vec<(usize, usize, Removed)> = layout
        .serves
        .iter()
        .map(|call| (call.start, call.end, Removed::Statement))
        .collect();
    let mut kept = BTreeSet::new();
    for import in &layout.imports {
        if !(homes.contains_key(&import.module) && kept.insert(import.module)) {
            removals.push((import.start, import.end, Removed::Import));
        }
    }
    let text = remove(text, removals);
    let layout = source::scan(&text);
    let mut edits: Vec<(usize, String)> = Vec::new();
    for (module, principles) in &homes {
        let place = &layout.modules[*module];
        let indent = if *module == 0 {
            String::new()
        } else {
            let opened = line_start(&text, place.open - 1);
            format!("{}    ", leading_whitespace(&text[opened..]))
        };
        let (position, prefix) = if *module == 0 {
            let newline = if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            (text.len(), newline)
        } else {
            let begin = line_start(&text, place.close);
            if !text[begin..place.close].trim().is_empty() {
                unplaced.push(format!(
                    "module closing on line {} shares it with code",
                    text[..place.close].matches('\n').count() + 1
                ));
                continue;
            }
            (begin, "")
        };
        let separate = match previous_line(&text, position) {
            Some((_, line)) => !(line.trim().is_empty() || line.trim_end().ends_with('{')),
            None => false,
        };
        let mut block = String::from(prefix);
        if separate || !prefix.is_empty() {
            block.push('\n');
        }
        for (principle, names) in principles {
            block.push_str(&statement(&indent, *principle, names));
        }
        edits.push((position, block));
        if !layout.imports.iter().any(|import| import.module == *module) {
            let begin = line_start(&text, place.first);
            if !text[begin..place.first].trim().is_empty() {
                unplaced.push(format!(
                    "module opening on line {} shares it with code",
                    text[..place.first].matches('\n').count() + 1
                ));
                continue;
            }
            let space = if text[begin..].trim_start().starts_with("use ") {
                ""
            } else {
                "\n"
            };
            let indent = leading_whitespace(&text[begin..]);
            edits.push((begin, format!("{indent}{IMPORT}\n{space}")));
        }
    }
    edits.sort_by_key(|edit| Reverse(edit.0));
    let mut text = text;
    for (position, inserted) in edits {
        text.insert_str(position, &inserted);
    }
    (text, unplaced)
}

#[derive(Debug, Default)]
pub struct Rewrites {
    pub files: BTreeMap<String, String>,
    pub unplaced: Vec<String>,
}

pub fn rewrite_all(root: &Path, plan: &Plan) -> Result<Rewrites> {
    let mut rewrites = Rewrites {
        unplaced: plan.unplaced.clone(),
        ..Rewrites::default()
    };
    let none = CaseServes::new();
    for journey in Journey::ALL {
        let relative = journey.source();
        let text = rewrites.text(root, relative)?;
        let wanted = plan.cases.get(journey).unwrap_or(&none);
        rewrites.keep(relative, &text, rewrite_cases(&text, wanted)?);
    }
    let empty = TestServes::new();
    for relative in rust_files(root)? {
        let text = rewrites.text(root, &relative)?;
        let layout = source::scan(&text);
        let wanted = plan.tests.get(&relative);
        if wanted.is_none() && layout.serves.is_empty() && layout.imports.is_empty() {
            continue;
        }
        let (rewritten, missing) = rewrite_tests(&text, wanted.unwrap_or(&empty));
        rewrites.unplaced.extend(
            missing
                .into_iter()
                .map(|reason| format!("{relative}: {reason}")),
        );
        rewrites.keep(&relative, &text, rewritten);
    }
    let rules = rewrites.text(root, super::RULES)?;
    rewrites.keep(super::RULES, &rules, rewrite_rules(&rules, &plan.rules));
    Ok(rewrites)
}

impl Rewrites {
    fn text(&self, root: &Path, relative: &str) -> Result<String> {
        match self.files.get(relative) {
            Some(text) => Ok(text.clone()),
            None => fs::read_to_string(root.join(relative))
                .with_context(|| format!("Reading {relative}")),
        }
    }

    fn keep(&mut self, relative: &str, before: &str, after: String) {
        if after != before {
            self.files.insert(relative.to_owned(), after);
        }
    }
}

pub fn write(root: &Path, declared: &Declared) -> Result<String> {
    let plan = Plan::of(declared);
    let rewrites = rewrite_all(root, &plan)?;
    for (relative, text) in &rewrites.files {
        fs::write(root.join(relative), text).with_context(|| format!("Writing {relative}"))?;
    }
    let sources: Vec<&String> = rewrites
        .files
        .keys()
        .filter(|relative| relative.ends_with(".rs"))
        .collect();
    if !sources.is_empty() {
        let status = Command::new("rustfmt")
            .current_dir(root)
            .args(["--edition", "2024"])
            .args(&sources)
            .status()
            .context("rustfmt")?;
        ensure!(status.success(), "rustfmt failed on the rewritten files");
    }
    let mut report = format!(
        "serves written: {} journey cases, {} tests, {} rules; {} files changed\n",
        plan.cases_served(),
        plan.tests_served(),
        plan.rules.len(),
        rewrites.files.len()
    );
    for link in &rewrites.unplaced {
        let _ = writeln!(report, "not placed: {link}");
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declared_invariants::Model;
    use std::path::Path;

    fn wanted(rows: &[(Principle, &[&str])]) -> TestServes {
        rows.iter()
            .map(|(principle, names)| (*principle, names.iter().map(|n| (*n).to_owned()).collect()))
            .collect()
    }

    const NESTED: &str = "use std::fs;\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn a_one() {}\n\n    #[test]\n    fn b_two() {}\n}\n";

    const WITH_CALLS: &str = "use std::fs;\n\n#[cfg(test)]\nmod tests {\n    use voyager_principles::serves;\n    use super::*;\n\n    #[test]\n    fn a_one() {}\n\n    #[test]\n    fn b_two() {}\n\n    serves!(Principle::WorkIsNeverLost, a_one);\n    serves!(Principle::EveryEffectIsKnown, a_one, b_two);\n}\n";

    #[test]
    fn a_test_module_gains_its_import_and_one_call_per_principle() {
        let (text, unplaced) = rewrite_tests(
            NESTED,
            &wanted(&[
                (Principle::EveryEffectIsKnown, &["a_one", "b_two"]),
                (Principle::WorkIsNeverLost, &["a_one"]),
            ]),
        );
        assert_eq!(text, WITH_CALLS);
        assert!(unplaced.is_empty(), "{unplaced:?}");
    }

    #[test]
    fn rewriting_again_changes_nothing_and_an_empty_wish_restores_the_source() {
        let both = wanted(&[
            (Principle::EveryEffectIsKnown, &["a_one", "b_two"]),
            (Principle::WorkIsNeverLost, &["a_one"]),
        ]);
        let (once, _) = rewrite_tests(NESTED, &both);
        assert_eq!(rewrite_tests(&once, &both).0, once);
        assert_eq!(rewrite_tests(&once, &TestServes::new()).0, NESTED);
    }

    #[test]
    fn a_changed_wish_replaces_the_calls_and_keeps_the_import_once() {
        let (text, _) = rewrite_tests(
            WITH_CALLS,
            &wanted(&[(Principle::WorkIsNeverLost, &["b_two"])]),
        );
        assert_eq!(text.matches("use voyager_principles::serves;").count(), 1);
        assert!(
            text.contains("serves!(Principle::WorkIsNeverLost, b_two);"),
            "{text}"
        );
        assert!(!text.contains("EveryEffectIsKnown"), "{text}");
    }

    #[test]
    fn a_file_of_tests_takes_its_calls_at_the_end_of_the_file() {
        let source = "use std::fs;\n\n#[test]\nfn lone() {}\n";
        let (text, unplaced) = rewrite_tests(
            source,
            &wanted(&[(Principle::ContextIsExplicit, &["lone"])]),
        );
        assert_eq!(
            text,
            "use voyager_principles::serves;\nuse std::fs;\n\n#[test]\nfn lone() {}\n\nserves!(Principle::ContextIsExplicit, lone);\n"
        );
        assert!(unplaced.is_empty(), "{unplaced:?}");
        assert_eq!(rewrite_tests(&text, &TestServes::new()).0, source);
    }

    #[test]
    fn a_name_in_two_modules_is_served_in_each_and_a_method_or_missing_fn_is_not_placed() {
        let source = "mod a {\n    fn same() {}\n}\nmod b {\n    fn same() {}\n    impl X {\n        fn method(&self) {}\n    }\n}\n";
        let (text, unplaced) = rewrite_tests(
            source,
            &wanted(&[(Principle::VoiceIsThePersons, &["same", "method", "ghost"])]),
        );
        assert_eq!(
            text.matches("serves!(Principle::VoiceIsThePersons, same);")
                .count(),
            2,
            "{text}"
        );
        assert_eq!(
            unplaced,
            [
                "voice-is-the-persons ghost, which is no module-level fn",
                "voice-is-the-persons method, which is no module-level fn"
            ]
        );
    }

    #[test]
    fn a_long_call_is_written_the_way_rustfmt_writes_it() {
        let names: BTreeSet<&str> = [
            "a_long_name_for_one_test",
            "a_long_name_for_another",
            "a_third",
        ]
        .into();
        assert_eq!(
            statement("    ", Principle::ProgramsOutliveViews, &names),
            "    serves!(\n        Principle::ProgramsOutliveViews,\n        a_long_name_for_another,\n        a_long_name_for_one_test,\n        a_third\n    );\n"
        );
        let short: BTreeSet<&str> = ["a"].into();
        assert_eq!(
            statement("", Principle::ProgramsOutliveViews, &short),
            "serves!(Principle::ProgramsOutliveViews, a);\n"
        );
    }

    const CASES: &str = "use x;\n\ncases! {\n    Open => \"open\" setup,\n    Send serves Principle::VoiceIsThePersons => \"send\",\n    Quit => \"quit\";\n    \"send\" needs \"open\",\n}\n\nfn after() {\n    Wrong => \"not a case\";\n}\n";

    #[test]
    fn a_case_line_takes_its_principles_in_enum_order_and_keeps_its_setup_mark() {
        let wanted: CaseServes = [
            (
                "open".to_owned(),
                [Principle::WorkIsNeverLost, Principle::ProgramsOutliveViews].into(),
            ),
            ("quit".to_owned(), [Principle::ChecksTellTheTruth].into()),
        ]
        .into();
        let text = rewrite_cases(CASES, &wanted).unwrap();
        assert_eq!(
            text,
            "use x;\n\ncases! {\n    Open serves Principle::ProgramsOutliveViews | Principle::WorkIsNeverLost => \"open\" setup,\n    Send => \"send\",\n    Quit serves Principle::ChecksTellTheTruth => \"quit\";\n    \"send\" needs \"open\",\n}\n\nfn after() {\n    Wrong => \"not a case\";\n}\n"
        );
        assert_eq!(rewrite_cases(&text, &wanted).unwrap(), text);
        assert_eq!(
            rewrite_cases(&text, &CaseServes::new()).unwrap(),
            CASES.replace(" serves Principle::VoiceIsThePersons", "")
        );
        assert!(rewrite_cases("fn none() {}\n", &wanted).is_err());
    }

    const RULES: &str = "rules:\n  - id: first\n    check: a\n  - id: second\n    principle: checks-tell-the-truth\n    check: b\n  - id: third\n    principle: work-is-never-lost\n    check: c\n";

    #[test]
    fn a_rule_takes_its_principle_key_after_its_id_and_a_rule_left_alone_keeps_its_own() {
        let wanted: BTreeMap<String, Principle> = [
            ("first".to_owned(), Principle::OneSourceForEachFact),
            ("second".to_owned(), Principle::EveryEffectIsKnown),
        ]
        .into();
        let text = rewrite_rules(RULES, &wanted);
        assert_eq!(
            text,
            "rules:\n  - id: first\n    principle: one-source-for-each-fact\n    check: a\n  - id: second\n    principle: every-effect-is-known\n    check: b\n  - id: third\n    principle: work-is-never-lost\n    check: c\n"
        );
        assert_eq!(rewrite_rules(&text, &wanted), text);
    }

    fn seed(extra: &str) -> Model {
        let base = r#"
[[principle]]
id = "every-effect-is-known"
says = "Known."
source = "a"
check = ["gate:shared", "gate:ours"]

[[principle]]
id = "work-is-never-lost"
says = "Kept."
source = "a"
check = ["manual:Isaac by ear"]

[[envelope]]
id = "latency"
fact = "Reply time."
command = "Time it."
measured = ""
expires = "When Core changes"
confidence = "inferred"

[[out_of_scope]]
id = "other-os"
state = "Another platform."
why = "Linux only."
revisit_when = "A port starts."
confidence = "stated"
"#;
        Model::parse(&format!("{base}{extra}")).unwrap()
    }

    fn invariant(id: &str, principle: &str, guard: &str) -> String {
        format!(
            "\n[[invariant]]\nid = \"{id}\"\nprinciple = \"{principle}\"\nsays = \"s\"\nkind = \"user\"\nsource = \"a\"\nfeatures = []\nguard = [\"{guard}\"]\ncheck = []\nconfidence = \"stated\"\n"
        )
    }

    #[test]
    fn a_gate_names_one_principle_and_a_second_claim_on_it_is_not_placed() {
        let model = seed(&format!(
            "{}{}{}",
            invariant("one", "every-effect-is-known", "gate:guarded"),
            invariant("two", "work-is-never-lost", "gate:shared"),
            invariant("three", "work-is-never-lost", "gate:ours"),
        ));
        let declared = Declared::of(&model).unwrap();
        let plan = Plan::of(&declared);
        assert_eq!(
            plan.rules,
            [
                ("guarded".to_owned(), Principle::EveryEffectIsKnown),
                ("ours".to_owned(), Principle::EveryEffectIsKnown),
                ("shared".to_owned(), Principle::EveryEffectIsKnown),
            ]
            .into()
        );
        assert_eq!(
            declared.unplaced,
            [
                "work-is-never-lost gate:ours, which guards invariant three while the rule serves every-effect-is-known",
                "work-is-never-lost gate:shared, which guards invariant two while the rule serves every-effect-is-known",
                "work-is-never-lost manual:Isaac by ear",
            ]
        );
    }

    #[test]
    fn two_principles_guarded_by_one_rule_leave_it_unplaced() {
        let model = seed(&format!(
            "{}{}",
            invariant("one", "every-effect-is-known", "gate:both"),
            invariant("two", "work-is-never-lost", "gate:both"),
        ));
        let plan = Plan::of(&Declared::of(&model).unwrap());
        assert!(!plan.rules.contains_key("both"));
        assert!(
            plan.unplaced.contains(
                &"gate:both, which serves work-is-never-lost and every-effect-is-known, and a rule names one principle"
                    .to_owned()
            ),
            "{:?}",
            plan.unplaced
        );
    }

    #[test]
    fn rewriting_the_committed_tree_changes_nothing() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let registry = crate::features::Registry::parse(
            &std::fs::read_to_string(root.join(crate::features::REGISTRY)).unwrap(),
        )
        .unwrap();
        let ids = registry.feature.iter().map(|f| f.id.as_str()).collect();
        let model = crate::declared_invariants::load(&root, &ids).unwrap();
        let plan = Plan::of(&Declared::of(&model).unwrap());
        let rewrites = rewrite_all(&root, &plan).unwrap();
        let changed: Vec<&String> = rewrites.files.keys().collect();
        assert!(
            changed.is_empty(),
            "the codemod would still change {changed:?}"
        );
    }
}
