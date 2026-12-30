use super::layout::born;
use super::voyager_do::{Called, Voyager};
use super::{Cases, Verdict, cases};
use crate::inspection::Target;
use crate::native::{Native, Terminal, vessels};
use crate::x11::Key;
use anyhow::{Context as _, Result};
use std::fs;
use voyager_contract::{Action, RenameTarget, VesselId};

cases! {
    Listed => "a-type-declared-by-a-vessel-package-is-listed-in-the-picker" setup,
    Opens => "the-packaged-type-opens-at-revision-0-with-its-declared-state" setup,
    Acts => "a-declared-action-changes-the-shown-state" setup,
    Restored serves Principle::WorkIsNeverLost => "removing-and-restoring-a-vessel-package-keeps-its-vessels-and-their-state",
    LastGood serves Principle::WorkIsNeverLost => "a-broken-manifest-keeps-the-last-good-type-listed",
}

pub const CONTROL: Case = Case::LastGood;

pub(super) const TYPE: &str = "flag";
const MANIFEST: &str = "vessels/flag/manifest.json";

pub(super) fn open_picker(native: &Native, terminal: &Terminal) -> Result<()> {
    native.hover(&Target::name(&RenameTarget::Vessel {
        id: terminal.placement().clone(),
    }))?;
    native.click(&Target::split_right(terminal.placement()))
}

pub(super) fn opened(native: &Native, before: &voyager_contract::Layout) -> Result<VesselId> {
    made(native, before, TYPE, Target::manifest_state)
}

pub(super) fn made(
    native: &Native,
    before: &voyager_contract::Layout,
    type_id: &str,
    drawn: impl Fn(&VesselId) -> Target,
) -> Result<VesselId> {
    native.observe("the declared Vessel's state drawn", |seen| {
        let made = born(vessels(before), vessels(seen.document), |vessel| &vessel.id);
        let placement = made.first()?;
        let id = seen
            .document
            .vessels
            .iter()
            .find(|vessel| vessel.id == placement.vessel && vessel.type_id == type_id)?
            .id
            .clone();
        seen.shows(&drawn(&id)).then_some(id)
    })
}

pub fn drive(native: &mut Native, cases: &mut Cases<Case>) -> Result<()> {
    let terminal = Terminal::first(native)?;
    let (_, before) = native
        .document()?
        .context("The layout document is missing")?;
    cases.check(native, Case::Listed, |native| {
        open_picker(native, &terminal)?;
        let listed = native.observe("the declared type in the picker", |seen| {
            seen.shows(&Target::create_manifest(TYPE)).then_some(())
        });
        Ok(Verdict::new().expect(
            "the picker lists the type that only a manifest declares",
            listed.is_ok(),
        ))
    })?;
    let vessel = cases.make(native, Case::Opens, |native| {
        native.click(&Target::create_manifest(TYPE))?;
        let id = opened(native, &before)?;
        let shown = native.observe("the declared Vessel's initial state", |seen| {
            seen.label(&Target::manifest_state(&id))
                .filter(|label| label.contains("\"raised\":false"))
                .map(str::to_owned)
        })?;
        Ok((
            Verdict::new()
                .expect(
                    "the Vessel opens at revision 0 with the declared initial state",
                    shown.contains("revision 0"),
                )
                .observed("state label", shown)?,
            Some(id),
        ))
    })?;
    let Some(vessel) = vessel else { return Ok(()) };
    cases.check(native, Case::Acts, |native| {
        native.click(&Target::manifest_action(&vessel, "flip"))?;
        let shown = native.observe("the state after the declared action", |seen| {
            seen.label(&Target::manifest_state(&vessel))
                .filter(|label| label.contains("\"raised\":true"))
                .map(str::to_owned)
        })?;
        Verdict::new()
            .expect(
                "the shown revision advanced to 1",
                shown.contains("revision 1"),
            )
            .observed("state label", shown)
    })?;
    cases.check(native, Case::Restored, |native| {
        let voyager = Voyager::bound(native, "vessel-packages")?;
        let data = native.profile_path(&format!("data/{}.json", vessel.0));
        let saved = fs::read(&data).context("The flag Vessel saved no data after its action")?;
        let (_, placed) = native
            .document()?
            .context("The layout document is missing")?;
        let removed = package(
            native,
            &voyager,
            Action::RemoveVesselPackage {
                type_id: TYPE.into(),
            },
        )?;
        let offered_removed = offered(native, &terminal)?;
        let (_, while_removed) = native
            .document()?
            .context("The layout document is missing")?;
        let kept_removed = fs::read(&data).ok();
        let restored = package(
            native,
            &voyager,
            Action::RestoreVesselPackage {
                type_id: TYPE.into(),
            },
        )?;
        let offered_restored = offered(native, &terminal)?;
        native.close()?;
        native.launch()?;
        let shown = native.observe("the Vessel's state after the relaunch", |seen| {
            seen.label(&Target::manifest_state(&vessel))
                .map(str::to_owned)
        })?;
        let (_, relaunched) = native
            .document()?
            .context("The layout document is missing")?;
        Verdict::new()
            .expect(
                "removing the type returned Applied, and the creation menu stopped offering it",
                removed.applied() && !offered_removed,
            )
            .expect(
                "the removal left the layout and the Vessel's saved data as they were",
                while_removed == placed && kept_removed.as_deref() == Some(saved.as_slice()),
            )
            .expect(
                "restoring the type returned Applied, and the creation menu offered it again",
                restored.applied() && offered_restored,
            )
            .expect(
                "after a relaunch the Vessel is still placed and draws the state it had, revision 1 with raised true",
                relaunched == placed
                    && shown.contains("revision 1")
                    && shown.contains("\"raised\":true"),
            )
            .observed("removed", &removed)?
            .observed("restored", &restored)?
            .observed("offered while removed", offered_removed)?
            .observed("offered after the restore", offered_restored)?
            .observed("state label", shown)
    })?;
    cases.check(native, Case::LastGood, |native| {
        fs::write(native.profile_path(MANIFEST), "{\"contract\": 1}")?;
        open_picker(native, &terminal)?;
        let listed = native.observe("the last good type still in the picker", |seen| {
            seen.shows(&Target::create_manifest(TYPE)).then_some(())
        });
        Ok(Verdict::new().expect(
            "the type of the last good manifest stays listed after a broken edit",
            listed.is_ok(),
        ))
    })
}

fn offered(native: &Native, terminal: &Terminal) -> Result<bool> {
    native.settle(
        "the window at rest",
        |seen| Some(seen.frame.sequence),
        |_| true,
    )?;
    open_picker(native, terminal)?;
    let listed = native.observe("the creation menu with its choices drawn", |seen| {
        seen.shows(&Target::worker("terminal"))
            .then(|| seen.shows(&Target::create_manifest(TYPE)))
    })?;
    native.press(Key::Escape)?;
    native.observe("the creation menu closed", |seen| {
        (!seen.shows(&Target::worker("terminal"))).then_some(())
    })?;
    Ok(listed)
}

pub(super) fn package(native: &Native, voyager: &Voyager, action: Action) -> Result<Called> {
    let inspected = voyager.inspect(native)?;
    voyager.workspace(native, inspected.version(), serde_json::to_value(action)?)
}
