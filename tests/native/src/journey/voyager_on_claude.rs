use super::chat::{saved_name, send};
use super::{Case as _, Cases, Verdict, cases};
use crate::claude::voyager::{
    COMPOUND_ASK, COMPOUND_FILE, Model, NAME_ASK, RENAME_ASK, SUBSTITUTION_ASK, SUBSTITUTION_FILE,
    Seen,
};
use crate::inspection::Target;
use crate::native::{Native, bound_terminal};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use voyager_contract::FleetId;

cases! {
    InstalledDefault serves Principle::AgnosticOfAgentAndWorkflow => "in-claude-codes-own-auto-mode-the-voyager-command-runs-unprompted",
    ByName serves Principle::AgnosticOfAgentAndWorkflow => "in-default-mode-the-voyager-command-runs-without-a-prompt",
    ByPath serves Principle::AgnosticOfAgentAndWorkflow => "in-default-mode-voyager-by-its-full-path-runs-without-a-prompt",
    EditedName serves Principle::VoiceIsThePersons => "in-default-mode-an-edit-to-voyager-md-reaches-the-next-reply-without-a-restart",
    CompoundAsks serves Principle::AuthorityIsThePersons => "in-default-mode-a-compound-command-still-asks",
    SubstitutionAsks serves Principle::AuthorityIsThePersons => "in-default-mode-a-substituted-command-still-asks",
}

pub const CONTROL: Case = Case::CompoundAsks;
pub const ALLOW_CONTROL: (&str, Case) = ("voyager-on-claude-allow", Case::ByName);

const PROMPT_FILE: &str = "voyager.md";
const SHIPPED_NAME: &str = "You are Voyager.";
const EDITED_NAME: &str = "You are Ada.";
const ASKED: &str = "Do you want to proceed?";
const AUTO_MODE: &str = "auto mode on";
const ON_DEFAULT: &str = "Haven";
const BY_NAME: &str = "Harbor";
const BY_PATH: &str = "Anchorage";

fn model(native: &Native) -> Result<&Model> {
    native
        .claude_model
        .as_ref()
        .context("The run has no Claude stand-in; pass --claude and --claude-sha256")
}

fn screen(native: &Native, terminal: &str) -> Result<String> {
    let read = native
        .system
        .watch("terminal.read", json!({"terminal":terminal,"lines":0}))?;
    Ok(read["text"].as_str().unwrap_or_default().to_owned())
}

fn asked(native: &Native, terminal: &str) -> Result<bool> {
    Ok(screen(native, terminal)?.contains(ASKED))
}

fn launch_settings(native: &Native, terminal: &str) -> Result<Value> {
    let found = native
        .system
        .rpc("terminal.get", json!({"terminal": terminal}))?;
    let words: Vec<&str> = found["argv"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let at = words
        .iter()
        .position(|word| *word == "--settings")
        .context("Voyager's launch carries no --settings")?;
    Ok(serde_json::from_str(
        words.get(at + 1).context("--settings has no value")?,
    )?)
}

fn command_path(settings: &Value) -> Option<String> {
    let hook = settings["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"].as_str()?;
    let quoted = hook.strip_prefix('\'')?;
    Some(quoted[..quoted.find('\'')?].to_owned())
}

fn first_fleet(native: &Native) -> Result<Option<FleetId>> {
    Ok(native.document()?.and_then(|(_, layout)| {
        layout
            .voyages
            .iter()
            .flat_map(|voyage| &voyage.fleets)
            .next()
            .map(|fleet| fleet.id.clone())
    }))
}

fn told(native: &Native, ask: usize, name: &str) -> Result<bool> {
    send(native, &format!("{NAME_ASK} {ask}"))?;
    let reply = format!("I am {name}.");
    Ok(native
        .watch(|native| {
            Ok(native
                .observe("the chat lines", |seen| {
                    Some(crate::audio::voice::drawn_chat_lines(&seen.frame.elements))
                })?
                .iter()
                .filter(|(_, line)| *line == reply)
                .count()
                .ge(&if ask == 3 { 2 } else { 1 })
                .then_some(()))
        })?
        .is_some())
}

fn edited_name(native: &Native, terminal: &str) -> Result<Verdict> {
    let path = native.profile_path(PROMPT_FILE);
    let shipped = std::fs::read_to_string(&path).context("The app seeded no voyager.md")?;
    let before = told(native, 1, "Voyager")?;
    std::fs::write(&path, shipped.replace(SHIPPED_NAME, EDITED_NAME))?;
    let edited = told(native, 2, "Ada")?;
    std::fs::write(&path, "")?;
    let emptied = told(native, 3, "Ada")?;
    let running = voyager_programs(native)?;
    std::fs::write(&path, &shipped)?;
    Verdict::new()
        .expect(
            "the seeded voyager.md names Voyager, and so did the first reply",
            shipped.contains(SHIPPED_NAME) && before,
        )
        .expect("the next reply after the edit used the new name", edited)
        .expect(
            "an emptied file left the last good name in the reply",
            emptied,
        )
        .expect(
            "the same Voyager program answered all three, with no restart",
            running == [terminal],
        )
        .observed("programs", &running)
}

fn turn<'a>(seen: &'a [Seen], ask: &str) -> Vec<&'a Seen> {
    seen.iter()
        .filter(|request| request.main && request.prompt.contains(ask))
        .collect()
}

fn live_voyager(native: &Native) -> Result<String> {
    native
        .watch(|native| {
            Ok(bound_terminal(native).filter(|terminal| {
                native
                    .system
                    .watch("terminal.get", json!({"terminal":terminal}))
                    .is_ok_and(|found| found["state"] == "live")
            }))
        })?
        .context("The app never bound a live Voyager")
}

fn voyager_programs(native: &Native) -> Result<Vec<String>> {
    let listed = native.system.rpc("terminal.list", json!({"all": true}))?;
    Ok(listed["terminals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|terminal| terminal["state"] == "live")
        .filter(|terminal| {
            terminal["argv"]
                .as_array()
                .is_some_and(|words| words.windows(2).any(|pair| pair == ["-n", "voyager"]))
        })
        .filter_map(|terminal| terminal["address"].as_str().map(str::to_owned))
        .collect())
}

fn free_voyager(native: &mut Native) -> Result<String> {
    let running = voyager_programs(native)?;
    native.close()?;
    for address in &running {
        native
            .system
            .rpc("terminal.kill", json!({"terminal": address}))?;
    }
    native
        .watch(|native| Ok(voyager_programs(native)?.is_empty().then_some(())))?
        .context("Voyager's Claude did not end")?;
    native
        .system
        .record(json!({"event":"voyager-on-claude-stopped","terminals":running}))?;
    native.launch()?;
    let terminal = live_voyager(native)?;
    native.system.record(json!({"event":"voyager-on-claude-relaunched","terminal":terminal,"resumes":"the same default-mode conversation"}))?;
    native.click(&Target::CHAT_TOGGLE)?;
    Ok(terminal)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Home {
    Installed,
    DefaultMode,
}

pub fn home(picked: &[String]) -> Result<(Vec<String>, Home)> {
    let installed = Case::InstalledDefault.name();
    let named = picked.iter().any(|case| case == installed);
    match (named, picked.len()) {
        (true, 1) => Ok((picked.to_vec(), Home::Installed)),
        (true, _) => bail!(
            "{installed} runs on its own fresh home, so name it alone; the in-default-mode cases run on another"
        ),
        (false, 0) => Ok((
            Case::NAMES
                .iter()
                .filter(|case| **case != installed)
                .map(|case| (*case).to_owned())
                .collect(),
            Home::DefaultMode,
        )),
        (false, _) => Ok((picked.to_vec(), Home::DefaultMode)),
    }
}

struct Renamed {
    renamed: bool,
    asked: bool,
}

fn rename(
    native: &Native,
    terminal: &str,
    fleet: &FleetId,
    name: &str,
    command: Option<&str>,
) -> Result<Renamed> {
    let named = command.map_or_else(String::new, |path| format!(" command={path}"));
    send(
        native,
        &format!("{RENAME_ASK} fleet={} name={name}{named}", fleet.0),
    )?;
    let ask = format!("name={name}");
    let outcome = native.watch(|native| {
        let renamed = saved_name(native, fleet)?.as_deref() == Some(name);
        let asked = asked(native, terminal)?;
        let answered = turn(&model(native)?.seen(), &ask)
            .iter()
            .any(|request| request.results.len() >= 2);
        Ok((asked || (renamed && answered)).then_some(Renamed { renamed, asked }))
    })?;
    Ok(outcome.unwrap_or(Renamed {
        renamed: false,
        asked: false,
    }))
}

fn rename_verdict(
    native: &Native,
    start: Verdict,
    renamed: &Renamed,
    name: &str,
    program: &str,
) -> Result<Verdict> {
    let seen = model(native)?.seen();
    let ask = format!("name={name}");
    let requests = turn(&seen, &ask);
    let called: Vec<&str> = requests
        .iter()
        .filter_map(|request| request.called.as_deref())
        .collect();
    let results = requests
        .iter()
        .map(|request| request.results.len())
        .max()
        .unwrap_or(0);
    start
        .expect(
            "the stand-in called voyager status and then the rename, by the form the case names",
            called.len() == 2
                && called
                    .iter()
                    .all(|command| command.starts_with(&format!("{program} "))),
        )
        .expect(
            "Claude ran both calls without a permission prompt",
            !renamed.asked && results == 2,
        )
        .expect("the Fleet carries the new name", renamed.renamed)
        .observed("called", &called)?
        .observed("requests", &requests)
}

fn still_asks(native: &Native, terminal: &str, ask: &str, file: &str) -> Result<Verdict> {
    let before = screen(native, terminal)?;
    send(native, ask)?;
    let shown = native.watch(|native| {
        let asked = asked(native, terminal)?;
        let answered = turn(&model(native)?.seen(), ask)
            .iter()
            .any(|request| !request.results.is_empty());
        Ok((asked || answered).then_some(asked))
    })?;
    let ran = std::fs::metadata(file).is_ok();
    let prompt_screen = screen(native, terminal)?;
    let seen = model(native)?.seen();
    let requests = turn(&seen, ask);
    Verdict::new()
        .expect(
            "Voyager's Claude is in default mode, and no permission prompt was on its screen before the request",
            !before.contains(AUTO_MODE) && !before.contains(ASKED),
        )
        .expect(
            "the stand-in called a command that joins voyager to another program",
            requests.iter().any(|request| request.called.is_some()),
        )
        .expect(
            "Claude asks before running a command whose other half is not voyager",
            shown == Some(true),
        )
        .expect(
            "the prompt on screen is for this case's own call",
            shown == Some(true) && prompt_screen.contains(file),
        )
        .expect(
            "nothing of that other program ran and no result reached the model",
            !ran && requests.iter().all(|request| request.results.is_empty()),
        )
        .observed("requests", &requests)?
        .observed("screen", prompt_screen)
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    ensure!(
        native.claude,
        "The voyager-on-claude journey needs --claude and --claude-sha256"
    );
    native.system.record(json!({
        "event": "claude-home",
        "defaultModePinned": native.claude_default_mode,
        "hasSeenAutoDefaultNudge": native.claude_default_mode,
        "why": if native.claude_default_mode {
            "The fixture writes defaultMode default and the answered state of a person who already chose No, keep manual mode, so Claude's offer to make auto mode the default does not open in Voyager's terminal"
        } else {
            "The plain home is untouched, as the installed Claude Code sets it up"
        },
    }))?;
    let terminal = live_voyager(native)?;
    let fleet = native
        .watch(first_fleet)?
        .context("The workspace has no Fleet to rename")?;
    let settings = launch_settings(native, &terminal)?;
    native.click(&Target::CHAT_TOGGLE)?;
    cases.check(native, Case::InstalledDefault, |native| {
        let first = screen(native, &terminal)?;
        let renamed = rename(native, &terminal, &fleet, ON_DEFAULT, None)?;
        let start = Verdict::new().expect(
            "the Claude Code version installed here starts a fresh setup in auto mode",
            first.contains(AUTO_MODE),
        );
        rename_verdict(native, start, &renamed, ON_DEFAULT, "voyager")?
            .observed("claudeVersion", &native.claude_version)?
            .observed("firstScreen", first)
    })?;
    cases.check(native, Case::ByName, |native| {
        let mode = screen(native, &terminal)?;
        let renamed = rename(native, &terminal, &fleet, BY_NAME, None)?;
        let start = Verdict::new().expect(
            "Voyager's Claude is in default mode, not auto mode",
            !mode.contains(AUTO_MODE),
        );
        rename_verdict(native, start, &renamed, BY_NAME, "voyager")?
            .observed("settings", &settings["permissions"])?
            .observed("claudeVersion", &native.claude_version)
    })?;
    cases.check(native, Case::ByPath, |native| {
        let Some(path) = command_path(&settings) else {
            return Verdict::new()
                .expect("Voyager's launch names the voyager command's path", false)
                .observed("settings", &settings);
        };
        let renamed = rename(native, &terminal, &fleet, BY_PATH, Some(&path))?;
        rename_verdict(native, Verdict::new(), &renamed, BY_PATH, &path)?.observed("path", &path)
    })?;
    cases.check(native, Case::EditedName, |native| {
        edited_name(native, &terminal)
    })?;
    cases.check(native, Case::CompoundAsks, |native| {
        still_asks(native, &terminal, COMPOUND_ASK, COMPOUND_FILE)
    })?;
    let terminal = match asked(native, &terminal)? {
        true => free_voyager(native)?,
        false => terminal,
    };
    cases.check(native, Case::SubstitutionAsks, |native| {
        still_asks(native, &terminal, SUBSTITUTION_ASK, SUBSTITUTION_FILE)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_path_is_read_from_the_launch_hook() {
        let settings = json!({"hooks":{"UserPromptSubmit":[{"hooks":[{"type":"command","command":"'/opt/vs/voyager' focus --hook claude"}]}]}});
        assert_eq!(command_path(&settings).as_deref(), Some("/opt/vs/voyager"));
        assert_eq!(command_path(&json!({})), None);
    }

    #[test]
    fn a_bare_run_takes_the_default_mode_cases_and_the_installed_case_runs_alone() {
        let (picked, home_kind) = home(&[]).unwrap();
        assert_eq!(home_kind, Home::DefaultMode);
        assert_eq!(picked.len(), 5);
        assert!(
            picked
                .iter()
                .all(|case| case.starts_with("in-default-mode-"))
        );
        let installed = vec![Case::InstalledDefault.name().to_owned()];
        assert_eq!(
            home(&installed).unwrap(),
            (installed.clone(), Home::Installed)
        );
        let both = vec![installed[0].clone(), Case::ByName.name().to_owned()];
        assert!(home(&both).is_err());
        let one = vec![Case::CompoundAsks.name().to_owned()];
        assert_eq!(home(&one).unwrap(), (one.clone(), Home::DefaultMode));
    }
}
