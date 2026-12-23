mod codemod;
mod source;

use crate::declared_invariants::{Check, Guard, Model, PrincipleCheck};
use crate::features;
use crate::journey::Journey;
use crate::journey::controls::Basis;
use crate::manifest;
use anyhow::{Context, Result, bail};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::fs;
use std::path::Path;
use voyager_principles::Principle;

const RULES: &str = "tests/architecture/rules.yaml";
const SOURCE_ROOTS: [&str; 4] = ["app", "contract", "desktop", "tests"];
const SKIPPED_FOLDERS: [&str; 3] = ["target", "node_modules", "fixtures"];

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Link {
    Journey { journey: Journey, case: String },
    Test { path: String, name: String },
    Gate(String),
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Journey { journey, case } => write!(f, "journey:{}/{case}", journey.name()),
            Self::Test { path, name } => write!(f, "test:{path}#{name}"),
            Self::Gate(id) => write!(f, "gate:{id}"),
        }
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Links(BTreeMap<Principle, BTreeSet<Link>>);

impl Links {
    fn add(&mut self, principle: Principle, link: Link) {
        self.0.entry(principle).or_default().insert(link);
    }

    fn of(&self, principle: Principle) -> impl Iterator<Item = &Link> {
        self.0.get(&principle).into_iter().flatten()
    }

    #[cfg(test)]
    fn pairs(&self) -> BTreeSet<(Principle, &Link)> {
        self.0
            .iter()
            .flat_map(|(principle, links)| links.iter().map(|link| (*principle, link)))
            .collect()
    }

    #[cfg(test)]
    pub fn missing_from(&self, other: &Links) -> Vec<String> {
        let other = other.pairs();
        self.pairs()
            .into_iter()
            .filter(|pair| !other.contains(pair))
            .map(|(principle, link)| format!("{principle} {link}"))
            .collect()
    }
}

#[derive(Debug)]
pub struct Code {
    pub links: Links,
    pub problems: Vec<String>,
}

struct Rule {
    id: String,
    principle: Option<String>,
}

fn rule_list(yaml: &str) -> Vec<Rule> {
    let mut rules: Vec<Rule> = Vec::new();
    for line in yaml.lines() {
        if let Some(id) = line.strip_prefix("  - id:") {
            rules.push(Rule {
                id: id.trim().trim_matches(['\'', '"']).to_owned(),
                principle: None,
            });
        } else if let Some(principle) = line.strip_prefix("    principle:")
            && let Some(rule) = rules.last_mut()
        {
            rule.principle = Some(principle.trim().trim_matches(['\'', '"']).to_owned());
        }
    }
    rules
}

fn variant(name: &str) -> Option<Principle> {
    Principle::ALL
        .iter()
        .copied()
        .find(|principle| format!("{principle:?}") == name)
}

pub fn rust_files(root: &Path) -> Result<Vec<String>> {
    fn walk(root: &Path, folder: &Path, found: &mut Vec<String>) -> Result<()> {
        for entry in
            fs::read_dir(folder).with_context(|| format!("Reading {}", folder.display()))?
        {
            let path = entry?.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if path.is_dir() {
                if !SKIPPED_FOLDERS.contains(&name) && !name.starts_with('.') {
                    walk(root, &path, found)?;
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let relative = path.strip_prefix(root)?;
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    for folder in SOURCE_ROOTS {
        walk(root, &root.join(folder), &mut found)?;
    }
    found.sort();
    Ok(found)
}

pub fn from_code(root: &Path) -> Result<Code> {
    let mut links = Links::default();
    let mut problems = Vec::new();
    for journey in Journey::ALL {
        for (case, principles) in journey.cases().iter().zip(journey.serves()) {
            for principle in *principles {
                links.add(
                    *principle,
                    Link::Journey {
                        journey: *journey,
                        case: (*case).to_owned(),
                    },
                );
            }
        }
    }
    for path in rust_files(root)? {
        let text = fs::read_to_string(root.join(&path))?;
        if !text.contains("serves") {
            continue;
        }
        let layout = source::scan(&text);
        problems.extend(
            layout
                .problems
                .iter()
                .map(|problem| format!("{path}: {problem}")),
        );
        for call in &layout.serves {
            let Some(principle) = variant(&call.principle) else {
                problems.push(format!(
                    "{path}: serves! names unknown principle {}",
                    call.principle
                ));
                continue;
            };
            for name in &call.tests {
                if !layout
                    .functions
                    .iter()
                    .any(|function| function.name == *name)
                {
                    problems.push(format!(
                        "{path}: serves! names {name}, which is no fn of the file"
                    ));
                    continue;
                }
                links.add(
                    principle,
                    Link::Test {
                        path: path.clone(),
                        name: name.clone(),
                    },
                );
            }
        }
    }
    let rules = rule_list(&fs::read_to_string(root.join(RULES))?);
    for rule in &rules {
        match rule.principle.as_deref().map(str::parse::<Principle>) {
            Some(Ok(principle)) => links.add(principle, Link::Gate(rule.id.clone())),
            Some(Err(error)) => problems.push(format!("rule {}: {error}", rule.id)),
            None => problems.push(format!("rule {} names no principle", rule.id)),
        }
    }
    Ok(Code { links, problems })
}

#[derive(Debug, Default)]
pub struct Declared {
    pub links: Links,
    pub unplaced: Vec<String>,
}

impl Declared {
    fn place(&mut self, principle: Principle, check: &Check) {
        match check {
            Check::Journey { journey, case } => self.links.add(
                principle,
                Link::Journey {
                    journey: *journey,
                    case: case.clone(),
                },
            ),
            Check::Test(item) => self.links.add(
                principle,
                Link::Test {
                    path: item.path.clone(),
                    name: item.name.clone(),
                },
            ),
            Check::Perf(id) => self.set_aside(principle, format!("perf:{id}")),
            Check::Manual(how) => self.set_aside(principle, format!("manual:{how}")),
        }
    }

    fn set_aside(&mut self, principle: Principle, link: String) {
        self.unplaced.push(format!("{principle} {link}"));
    }

    pub fn of(model: &Model) -> Result<Self> {
        let mut declared = Self::default();
        let mut rule_owners: BTreeMap<&str, BTreeSet<Principle>> = BTreeMap::new();
        for entry in &model.principle {
            let principle: Principle = entry
                .id
                .parse()
                .with_context(|| format!("principle {}", entry.id))?;
            for check in &entry.check {
                match check {
                    PrincipleCheck::Check(check) => declared.place(principle, check),
                    PrincipleCheck::Gate(id) => {
                        declared.links.add(principle, Link::Gate(id.clone()));
                        rule_owners.entry(id).or_default().insert(principle);
                    }
                    PrincipleCheck::Formal(formal) => declared.set_aside(
                        principle,
                        format!("formal:{}:{}", formal.model, formal.property),
                    ),
                }
            }
            for item in &entry.types {
                declared.set_aside(principle, format!("types:{}#{}", item.path, item.name));
            }
        }
        let mut guards: BTreeMap<&str, BTreeSet<Principle>> = BTreeMap::new();
        for entry in &model.invariant {
            let principle: Principle = entry
                .principle
                .parse()
                .with_context(|| format!("invariant {}", entry.id))?;
            for check in &entry.check {
                declared.place(principle, check);
            }
            for guard in &entry.guard {
                let Guard::Gate(id) = guard else { continue };
                match rule_owners.get(id.as_str()) {
                    Some(owners) if owners.contains(&principle) => {}
                    Some(owners) => {
                        let owners: Vec<&str> = owners.iter().copied().map(Principle::id).collect();
                        declared.set_aside(
                            principle,
                            format!(
                                "gate:{id}, which guards invariant {} while the rule serves {}",
                                entry.id,
                                owners.join(" and ")
                            ),
                        );
                    }
                    None => {
                        guards.entry(id).or_default().insert(principle);
                    }
                }
            }
        }
        for (id, principles) in guards {
            for principle in principles {
                declared.links.add(principle, Link::Gate(id.to_owned()));
            }
        }
        declared.unplaced.sort();
        declared.unplaced.dedup();
        Ok(declared)
    }
}

fn control_of(journey: Journey, case: &str) -> Option<Basis> {
    let rows = std::iter::once(journey.control()).chain(journey.more_controls());
    let bases: Vec<Basis> = rows
        .filter(|row| row.case == Some(case))
        .map(|row| row.basis)
        .collect();
    bases
        .iter()
        .find(|basis| matches!(basis, Basis::Recorded))
        .or(bases.first())
        .copied()
}

pub struct Report {
    pub text: String,
    pub holds: bool,
}

pub fn report(code: &Code) -> Report {
    let mut text = String::new();
    let mut holds = code.problems.is_empty();
    let mut controlled = 0;
    for principle in Principle::ALL.iter().copied() {
        let links: Vec<&Link> = code.links.of(principle).collect();
        let count = |keep: fn(&Link) -> bool| links.iter().filter(|link| keep(link)).count();
        let marks: Vec<Option<Basis>> = links
            .iter()
            .map(|link| match link {
                Link::Journey { journey, case } => control_of(*journey, case),
                Link::Test { .. } | Link::Gate(_) => None,
            })
            .collect();
        let judged = marks
            .iter()
            .filter(|mark| matches!(mark, Some(Basis::Recorded)))
            .count();
        let _ = writeln!(
            text,
            "{principle}: {} checks ({} journey cases, {} tests, {} rules), {judged} with a judged control",
            links.len(),
            count(|link| matches!(link, Link::Journey { .. })),
            count(|link| matches!(link, Link::Test { .. })),
            count(|link| matches!(link, Link::Gate(_))),
        );
        if links.is_empty() {
            holds = false;
            text.push_str("  no checks\n");
        }
        if judged == 0 {
            text.push_str("  no judged control case\n");
        } else {
            controlled += 1;
        }
        for (link, mark) in links.iter().zip(marks) {
            let note = match mark {
                Some(Basis::Recorded) => " (judged control)",
                Some(Basis::Predicted) => " (control predicted, not run)",
                None => "",
            };
            let _ = writeln!(text, "  {link}{note}");
        }
    }
    for problem in &code.problems {
        let _ = writeln!(text, "problem: {problem}");
    }
    let _ = writeln!(
        text,
        "{controlled} of {} principles have a judged control case",
        Principle::ALL.len()
    );
    Report { text, holds }
}

pub fn run(args: &[String]) -> Result<i32> {
    let root = manifest::repository()?;
    match args {
        [] => {
            let report = report(&from_code(&root)?);
            print!("{}", report.text);
            Ok(if report.holds { 0 } else { 1 })
        }
        [flag] if flag == "--write" => {
            let registry = features::load(&root)?;
            let ids = registry.feature.iter().map(|f| f.id.as_str()).collect();
            let model = crate::declared_invariants::load(&root, &ids)?;
            let outcome = codemod::write(&root, &Declared::of(&model)?)?;
            print!("{outcome}");
            Ok(0)
        }
        _ => bail!("Usage: principles [--write]"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declared_invariants;

    const NOT_IN_THE_TOML: &[(Principle, &str)] = &[(Principle::OneSourceForEachFact, "file-size")];

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn committed_model() -> Model {
        let root = root();
        let registry =
            features::Registry::parse(&fs::read_to_string(root.join(features::REGISTRY)).unwrap())
                .unwrap();
        let ids = registry.feature.iter().map(|f| f.id.as_str()).collect();
        declared_invariants::load(&root, &ids).unwrap()
    }

    fn links(rows: &[(Principle, Link)]) -> Links {
        let mut links = Links::default();
        for (principle, link) in rows {
            links.add(*principle, link.clone());
        }
        links
    }

    fn gate(id: &str) -> Link {
        Link::Gate(id.to_owned())
    }

    #[test]
    fn the_enum_and_the_declared_principles_name_the_same_ids() {
        let model = committed_model();
        let declared: BTreeSet<&str> = model
            .principle
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        let enumerated: BTreeSet<&str> =
            Principle::ALL.iter().copied().map(Principle::id).collect();
        assert_eq!(declared, enumerated);
        assert_eq!(model.principle.len(), Principle::ALL.len());
    }

    #[test]
    fn links_derived_from_code_equal_the_declared_links() {
        let code = from_code(&root()).unwrap();
        assert!(code.problems.is_empty(), "{:?}", code.problems);
        let declared = Declared::of(&committed_model()).unwrap();
        let extra: Vec<String> = NOT_IN_THE_TOML
            .iter()
            .map(|(principle, rule)| format!("{principle} gate:{rule}"))
            .collect();
        assert_eq!(code.links.missing_from(&declared.links), extra);
        assert_eq!(
            declared.links.missing_from(&code.links),
            Vec::<String>::new()
        );
    }

    #[test]
    fn what_the_declared_links_cannot_place_is_named() {
        let declared = Declared::of(&committed_model()).unwrap();
        assert_eq!(
            declared.unplaced,
            [
                "agnostic-of-agent-and-workflow gate:intended-edges, which guards invariant voice-reaches-voyager-through-its-adapter while the rule serves one-source-for-each-fact",
                "responsive-at-any-load perf:avatar-tool-calls",
                "responsive-at-any-load perf:typing-latency",
                "voice-is-the-persons manual:an agent proof where one exists, otherwise Isaac by ear",
            ]
        );
    }

    #[test]
    fn the_comparison_names_a_link_missing_on_either_side() {
        let journey = Link::Journey {
            journey: Journey::Chat,
            case: "send-message".to_owned(),
        };
        let both = links(&[
            (Principle::VoiceIsThePersons, journey.clone()),
            (Principle::OneSourceForEachFact, gate("file-size")),
        ]);
        assert!(both.missing_from(&both).is_empty());
        let without_journey = links(&[(Principle::OneSourceForEachFact, gate("file-size"))]);
        assert_eq!(
            both.missing_from(&without_journey),
            ["voice-is-the-persons journey:chat/send-message"]
        );
        assert!(without_journey.missing_from(&both).is_empty());
        let other_principle = links(&[
            (Principle::ContextIsExplicit, journey),
            (Principle::OneSourceForEachFact, gate("file-size")),
        ]);
        assert_eq!(
            both.missing_from(&other_principle),
            ["voice-is-the-persons journey:chat/send-message"]
        );
    }

    #[test]
    fn the_committed_code_gives_every_principle_a_check_and_lists_them_all() {
        let report = report(&from_code(&root()).unwrap());
        assert!(report.holds, "{}", report.text);
        for principle in Principle::ALL {
            assert!(
                report.text.contains(&format!("{principle}: ")),
                "{principle} is not listed"
            );
        }
        assert!(report.text.contains("  journey:quit-restore/quit-and-keep"));
        assert!(report.text.contains("  gate:one-vocabulary"));
        assert!(
            report.text.contains(
                "  test:app/tests/viewer_streams.rs#ended_terminals_do_not_exhaust_viewers"
            )
        );
    }

    #[test]
    fn a_principle_with_no_check_fails_the_report_and_one_with_no_judged_control_is_named() {
        let mut only_rules = Links::default();
        only_rules.add(Principle::OneSourceForEachFact, gate("file-size"));
        let report = report(&Code {
            links: only_rules,
            problems: Vec::new(),
        });
        assert!(!report.holds);
        assert!(
            report.text.contains("programs-outlive-views: 0 checks"),
            "{}",
            report.text
        );
        assert!(report.text.contains("  no checks\n"), "{}", report.text);
        assert!(
            report.text.contains("one-source-for-each-fact: 1 checks (0 journey cases, 0 tests, 1 rules), 0 with a judged control\n  no judged control case\n  gate:file-size"),
            "{}",
            report.text
        );
        assert!(
            report
                .text
                .contains("0 of 11 principles have a judged control case")
        );
    }

    #[test]
    fn a_judged_control_is_marked_on_its_case() {
        let case = Journey::Chat
            .control()
            .case
            .expect("chat's control names a case");
        let served = links(&[(
            Principle::EveryEffectIsKnown,
            Link::Journey {
                journey: Journey::Chat,
                case: case.to_owned(),
            },
        )]);
        let report = report(&Code {
            links: served,
            problems: vec!["a problem".to_owned()],
        });
        assert!(
            report
                .text
                .contains(&format!("  journey:chat/{case} (judged control)\n")),
            "{}",
            report.text
        );
        assert!(report.text.contains("every-effect-is-known: 1 checks (1 journey cases, 0 tests, 0 rules), 1 with a judged control"));
        assert!(report.text.contains("problem: a problem\n"));
        assert!(!report.holds);
    }

    #[test]
    fn rules_are_read_with_their_principle_keys() {
        let yaml = "rules:\n  - id: one\n    principle: work-is-never-lost\n    check: a\n  - id: 'two'\n    check: b\n  - id: three\n    principle: 'context-is-explicit'\n";
        let rules = rule_list(yaml);
        let read: Vec<(&str, Option<&str>)> = rules
            .iter()
            .map(|rule| (rule.id.as_str(), rule.principle.as_deref()))
            .collect();
        assert_eq!(
            read,
            [
                ("one", Some("work-is-never-lost")),
                ("two", None),
                ("three", Some("context-is-explicit"))
            ]
        );
    }

    #[test]
    fn a_variant_name_finds_its_principle() {
        for principle in Principle::ALL.iter().copied() {
            assert_eq!(variant(&format!("{principle:?}")), Some(principle));
        }
        assert_eq!(variant("EveryEfectIsKnown"), None);
    }
}
