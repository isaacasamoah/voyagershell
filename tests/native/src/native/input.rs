use super::{Defect, GLANCE, Native, POPOVER_AFTER_HOVER, STRIPS_AT_REST, Seen, hold};
use crate::inspection::{self, Target, Unseen, clear_of, contains, inside, region};
use crate::system::{PATIENCE, System, poll};
use crate::x11::{Chord, Clipboard, Echo, Exchange, Geometry, Pixels, Reading, Selection, Window};
use anyhow::{Context as _, Result, ensure};
use serde::Serialize;
use serde_json::json;
use voyager_contract::inspection::{Frame, Role};

const ECHO_POLL: std::time::Duration = std::time::Duration::from_millis(1);
const PRIMARY: u8 = 1;
const MIDDLE: u8 = 2;
const SECONDARY: u8 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wheel {
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Popover {
    pub above_unrest: usize,
    pub below_unrest: usize,
    pub above: usize,
    pub below: usize,
}

impl Popover {
    pub fn drawn(&self) -> bool {
        self.above > 0 || self.below > 0
    }
}

const STRIP_WIDTH: u16 = 200;
const STRIP_HEIGHT: u16 = 120;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Sight {
    pub at_ms: u64,
    pub pointer: (i16, i16),
    pub avatar: Option<Geometry>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Moved {
    pub at_ms: u64,
    pub x: i16,
    pub y: i16,
}

const GLIDE_STEP: std::time::Duration = std::time::Duration::from_millis(4);
pub const SIGHT_MOVES: usize = 5;

#[derive(Clone, Copy, Debug, Serialize)]
struct Aim {
    region: Geometry,
    avatar: Option<Geometry>,
    at: (i16, i16),
    sequence: u64,
}

impl Aim {
    fn still_under(&self, pointer: (i16, i16)) -> bool {
        contains(self.region, pointer)
            && !self.avatar.is_some_and(|avatar| contains(avatar, pointer))
    }
}

const HELD_BUTTON: u8 = 1;
const HELD_STEPS: i16 = 8;

#[must_use]
pub struct Held<'a> {
    native: &'a Native,
    at: (i16, i16),
    released: bool,
}

impl Held<'_> {
    pub fn toward(&mut self, to: (i16, i16)) -> Result<()> {
        let x11 = self.native.x11()?;
        let from = self.at;
        self.native.system.act(
            json!({"input":"held-move","button":HELD_BUTTON,"from":from,"to":to,"steps":HELD_STEPS}),
            || {
                for step in 1..=HELD_STEPS {
                    let x = from.0 + (to.0 - from.0) * step / HELD_STEPS;
                    let y = from.1 + (to.1 - from.1) * step / HELD_STEPS;
                    x11.move_to(x, y)?;
                    self.native.pointer()?;
                }
                Ok(())
            },
        )?;
        self.at = to;
        Ok(())
    }

    pub fn press(&self, chord: impl Into<Chord>) -> Result<()> {
        self.native.press(chord)
    }

    pub fn glide(&mut self, path: &[(i16, i16)]) -> Result<Vec<Moved>> {
        self.glide_with(path, |_| Ok(()))
    }

    pub fn glide_seen(&mut self, path: &[(i16, i16)]) -> Result<(Vec<Moved>, Vec<Sight>)> {
        let inspection = self.native.inspection();
        let mut sights = Vec::new();
        let moved = self.glide_with(path, |index| {
            if index % SIGHT_MOVES == 0 {
                let frame = inspection::read(&inspection)?;
                sights.push(Sight {
                    at_ms: super::settle::now_millis(),
                    pointer: path[index],
                    avatar: frame.and_then(|frame| {
                        Some(region(&frame, &Target::AVATAR.find(&frame)?.bounds))
                    }),
                });
            }
            Ok(())
        })?;
        Ok((moved, sights))
    }

    fn glide_with(
        &mut self,
        path: &[(i16, i16)],
        mut each: impl FnMut(usize) -> Result<()>,
    ) -> Result<Vec<Moved>> {
        let x11 = self.native.x11()?;
        let window = x11.geometry(self.native.window)?;
        let moved = self.native.system.act(
            json!({"input":"glide","button":HELD_BUTTON,"from":self.at,"moves":path.len(),"stepMicros":GLIDE_STEP.as_micros()}),
            || {
                let began = std::time::Instant::now();
                let mut moved = Vec::with_capacity(path.len());
                for (index, point) in path.iter().enumerate() {
                    let due = GLIDE_STEP * u32::try_from(index).unwrap_or(u32::MAX);
                    if let Some(wait) = due.checked_sub(began.elapsed()) {
                        std::thread::sleep(wait);
                    }
                    let (x, y) = (window.x + point.0, window.y + point.1);
                    x11.move_to(x, y)?;
                    moved.push(Moved {
                        at_ms: super::settle::now_millis(),
                        x,
                        y,
                    });
                    each(index)?;
                }
                Ok(moved)
            },
        )?;
        if let Some(last) = moved.last() {
            self.at = (last.x, last.y);
        }
        Ok(moved)
    }

    pub fn until<T>(&self, expected: &str, mut read: impl FnMut(&Seen) -> Option<T>) -> Result<T> {
        let x11 = self.native.x11()?;
        let (x, y) = self.at;
        let mut nudges = 0;
        let found = poll(PATIENCE, GLANCE, true, || {
            x11.move_to(x + 1, y)?;
            x11.move_to(x, y)?;
            nudges += 1;
            Ok(self.native.look(&mut read)?.ready())
        })?;
        self.native.system.record(
            json!({"event":"held-until","expected":expected,"nudges":nudges,"seen":found.is_some()}),
        )?;
        found.ok_or_else(|| Unseen(expected.into()).into())
    }

    pub fn release(mut self) -> Result<()> {
        self.released = true;
        let x11 = self.native.x11()?;
        self.native.system.act(
            json!({"input":"release","button":HELD_BUTTON,"at":self.at}),
            || x11.release(HELD_BUTTON),
        )
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if !self.released
            && let Ok(x11) = self.native.x11()
        {
            let released = x11.release(HELD_BUTTON);
            let _ = self.native.system.record(
                json!({"event":"release-on-drop","button":HELD_BUTTON,"error":released.err().map(|error| format!("{error:#}"))}),
            );
        }
    }
}

const DRAG_STEPS: i32 = 4;

fn along(from: (i16, i16), to: (i16, i16), step: i32) -> (i16, i16) {
    let part = |from: i16, to: i16| {
        (i32::from(from) + (i32::from(to) - i32::from(from)) * step / DRAG_STEPS) as i16
    };
    (part(from.0, to.0), part(from.1, to.1))
}

pub struct Clip<'a> {
    system: &'a System,
    owner: &'a Clipboard,
    ledgered: &'a mut usize,
}

impl Clip<'_> {
    pub fn window(&self) -> Window {
        self.owner.window()
    }

    pub fn own(&self, text: &str) -> Result<()> {
        self.own_in(Selection::Clipboard, text)
    }

    pub fn read(&self) -> Result<Reading> {
        self.read_in(Selection::Clipboard)
    }

    pub fn owner(&self) -> Result<Option<Window>> {
        self.owner_in(Selection::Clipboard)
    }

    pub fn own_in(&self, selection: Selection, text: &str) -> Result<()> {
        self.system.act(
            json!({"clipboard":"own","selection":selection,"text":text}),
            || self.owner.own(selection, text),
        )
    }

    pub fn disown_in(&self, selection: Selection) -> Result<()> {
        self.system
            .act(json!({"clipboard":"disown","selection":selection}), || {
                self.owner.disown(selection)
            })
    }

    pub fn read_in(&self, selection: Selection) -> Result<Reading> {
        self.system
            .act(json!({"clipboard":"read","selection":selection}), || {
                self.owner.read(selection)
            })
    }

    pub fn owner_in(&self, selection: Selection) -> Result<Option<Window>> {
        self.owner.owner(selection)
    }

    pub fn exchanges(&mut self) -> Result<Vec<Exchange>> {
        let seen = self.owner.exchanges();
        for exchange in seen.iter().skip(*self.ledgered) {
            self.system
                .record(json!({"event":"clipboard","seen":exchange}))?;
            *self.ledgered += 1;
        }
        Ok(seen)
    }
}

impl Native {
    pub fn hold(&self, target: &Target) -> Result<Held<'_>> {
        let aim = self.reach(target)?;
        let at = self.on_screen(target, aim)?;
        let x11 = self.x11()?;
        self.system.act(
            json!({"input":"hold","button":HELD_BUTTON,"target":target,"aim":aim}),
            || x11.hold(HELD_BUTTON),
        )?;
        Ok(Held {
            native: self,
            at,
            released: false,
        })
    }

    pub fn point_in(&self, target: &Target, across: f32, down: f32) -> Result<(i16, i16)> {
        let at = self.wait_for(&target.to_string(), PATIENCE, |frame| {
            let found = region(frame, &target.find(frame)?.bounds);
            let x = found.x + (f32::from(found.width) * across).round() as i16;
            let y = found.y + (f32::from(found.height) * down).round() as i16;
            let avatar = Target::AVATAR
                .find(frame)
                .map(|avatar| region(frame, &avatar.bounds));
            Some((x, y, avatar.is_some_and(|avatar| contains(avatar, (x, y)))))
        })?;
        ensure!(
            !at.2,
            "{target} at {across} across and {down} down is under the avatar"
        );
        let window = self.x11()?.geometry(self.window)?;
        Ok((window.x + at.0, window.y + at.1))
    }

    pub fn resize_window(&self, width: u16, height: u16) -> Result<()> {
        let x11 = self.x11()?;
        self.system.act(
            json!({"input":"resize","window":self.window,"size":[width,height]}),
            || x11.resize(self.window, width, height),
        )
    }

    pub fn window_bounds(&self) -> Result<Geometry> {
        self.x11()?.geometry(self.window)
    }

    pub fn window_size(&self) -> Result<(u16, u16)> {
        let window = self.x11()?.geometry(self.window)?;
        Ok((window.width, window.height))
    }

    pub fn click(&self, target: &Target) -> Result<()> {
        self.clicks(target, 1)
    }

    pub fn double_click(&self, target: &Target) -> Result<()> {
        self.clicks(target, 2)
    }

    pub fn context_click(&self, target: &Target) -> Result<()> {
        self.press_button(target, SECONDARY, 1)
    }

    pub fn middle_click(&self, target: &Target) -> Result<()> {
        self.press_button(target, MIDDLE, 1)
    }

    pub fn click_at(&self, target: &Target, at: (i16, i16)) -> Result<()> {
        let held = self.spot(target)?;
        ensure!(
            held.still_under(at),
            "{target} does not hold the click at {at:?} clear of the avatar"
        );
        let point = self.on_screen(target, Aim { at, ..held })?;
        let x11 = self.x11()?;
        let mut seen = None;
        self.system.act(
            json!({"input":"click","button":PRIMARY,"count":1,"target":target,"at":at,"aim":held}),
            || {
                x11.move_to(point.0, point.1)?;
                let reported = x11.pointer_at()?;
                seen = Some(reported);
                ensure!(
                    reported == point,
                    "the display reports the pointer at {reported:?} after a move to {point:?}"
                );
                x11.click(PRIMARY)
            },
        )?;
        self.system
            .record(json!({"event":"pointer-at","target":target,"expected":point,"seen":seen}))?;
        self.pointer()
    }

    fn clicks(&self, target: &Target, count: u8) -> Result<()> {
        self.press_button(target, PRIMARY, count)
    }

    fn press_button(&self, target: &Target, button: u8, count: u8) -> Result<()> {
        let aim = self.reach(target)?;
        let x11 = self.x11()?;
        self.system.act(
            json!({"input":"click","button":button,"count":count,"target":target,"aim":aim}),
            || (0..count).try_for_each(|_| x11.click(button)),
        )
    }

    pub fn hover(&self, target: &Target) -> Result<()> {
        self.reach(target).map(drop)
    }

    pub fn hover_popover(&self, target: &Target) -> Result<Popover> {
        let x11 = self.x11()?;
        let window = x11.geometry(self.window)?;
        let aim = self.spot(target)?;
        let left = (aim.at.0 - (STRIP_WIDTH / 2) as i16).max(0);
        let width = STRIP_WIDTH.min(window.width.saturating_sub(left as u16));
        let above_top = (aim.region.y - STRIP_HEIGHT as i16).max(0);
        let above = Geometry {
            x: left,
            y: above_top,
            width,
            height: (aim.region.y - above_top).max(0) as u16,
        };
        let below_top = aim.region.y + aim.region.height as i16;
        let below = Geometry {
            x: left,
            y: below_top,
            width,
            height: STRIP_HEIGHT.min(window.height.saturating_sub(below_top as u16)),
        };
        ensure!(
            above.height > 0 && below.height > 0 && width > 0,
            "No room beside {target} to look for a popover"
        );
        let corner = (window.x + 8, window.y + window.height as i16 - 8);
        self.system.act(
            json!({"input":"move","target":"a corner with no control","at":corner}),
            || x11.move_to(corner.0, corner.1),
        )?;
        hold(STRIPS_AT_REST)?;
        let look = |strip: Geometry| self.look_at(strip);
        let (above_rest, below_rest) = (look(above)?, look(below)?);
        hold(STRIPS_AT_REST)?;
        let (above_again, below_again) = (look(above)?, look(below)?);
        let above_unrest = above_rest.differing(&above_again);
        let below_unrest = below_rest.differing(&below_again);
        ensure!(
            above_unrest == 0 && below_unrest == 0,
            "The strips beside {target} changed with no pointer on it, so a popover cannot be told from a redraw: {above_unrest} and {below_unrest} pixels"
        );
        self.reach(target)?;
        hold(POPOVER_AFTER_HOVER)?;
        let (above_hover, below_hover): (Pixels, Pixels) = (look(above)?, look(below)?);
        let popover = Popover {
            above_unrest,
            below_unrest,
            above: above_rest.differing(&above_hover),
            below: below_rest.differing(&below_hover),
        };
        self.system.record(
            json!({"event":"popover-strips","target":target,"above":above,"below":below,"pixels":popover}),
        )?;
        Ok(popover)
    }

    pub fn drag(&self, from: &Target, onto: &Target) -> Result<()> {
        let end = self.spot(onto)?;
        let start = self.spot(from)?;
        let source = self.on_screen(from, start)?;
        let destination = self.on_screen(onto, end)?;
        let x11 = self.x11()?;
        self.system.act(
            json!({"input":"drag","button":1,"from":from,"onto":onto,"start":start,"end":end}),
            || {
                x11.move_to(source.0, source.1)?;
                x11.hold(1)?;
                let moved = x11.move_to(destination.0, destination.1);
                x11.release(1)?;
                moved
            },
        )?;
        self.pointer()
    }

    pub fn drag_from_corner(&self, inset: i16, by: (i16, i16)) -> Result<()> {
        let window = self.x11()?.geometry(self.window)?;
        let width = i16::try_from(window.width).context("The window is too wide to aim at")?;
        let height = i16::try_from(window.height).context("The window is too tall to aim at")?;
        let start = (window.x + width - inset, window.y + height - inset);
        let end = (start.0 + by.0, start.1 + by.1);
        let x11 = self.x11()?;
        self.system.act(
            json!({"input":"corner-drag","button":1,"window":self.window,"from":start,"to":end,"steps":DRAG_STEPS}),
            || {
                x11.move_to(start.0, start.1)?;
                x11.hold(1)?;
                let moved = (1..=DRAG_STEPS).try_for_each(|step| {
                    let (x, y) = along(start, end, step);
                    x11.move_to(x, y)
                });
                x11.release(1)?;
                moved
            },
        )?;
        self.pointer()
    }

    pub fn drag_across(&self, target: &Target, by: (i16, i16)) -> Result<()> {
        let from = self.spot(target)?.at;
        self.drag_between(target, from, (from.0 + by.0, from.1 + by.1))
    }

    pub fn drag_between(&self, target: &Target, from: (i16, i16), to: (i16, i16)) -> Result<()> {
        let held = self.spot(target)?;
        ensure!(
            held.still_under(from) && held.still_under(to),
            "{target} does not hold the drag from {from:?} to {to:?} clear of the avatar"
        );
        let start = self.on_screen(target, Aim { at: from, ..held })?;
        let end = self.on_screen(target, Aim { at: to, ..held })?;
        let x11 = self.x11()?;
        self.system.act(
            json!({"input":"drag","button":1,"target":target,"from":from,"to":to,"steps":DRAG_STEPS,"aim":held}),
            || {
                x11.move_to(start.0, start.1)?;
                x11.hold(1)?;
                let moved = (1..=DRAG_STEPS).try_for_each(|step| {
                    let (x, y) = along(start, end, step);
                    x11.move_to(x, y)
                });
                x11.release(1)?;
                moved
            },
        )?;
        self.pointer()
    }

    pub fn clipboard(&mut self) -> Result<Clip<'_>> {
        if self.clipboard.is_none() {
            let display = self
                .system
                .env
                .get("DISPLAY")
                .context("Missing owned display")?;
            self.clipboard = Some(Clipboard::connect(display)?);
        }
        Ok(Clip {
            system: &self.system,
            owner: self.clipboard.as_ref().context("Missing clipboard owner")?,
            ledgered: &mut self.ledgered,
        })
    }

    pub(super) fn release_clipboard(&mut self) -> Result<()> {
        if self.clipboard.is_none() {
            return Ok(());
        }
        let ledgered = self.clipboard()?.exchanges().map(drop);
        let stopped = self.clipboard.take().map_or(Ok(()), Clipboard::stop);
        ledgered.and(stopped)
    }

    pub fn wheel(&self, target: &Target, direction: Wheel, clicks: usize) -> Result<()> {
        let aim = self.reach(target)?;
        let x11 = self.x11()?;
        let button = match direction {
            Wheel::Up => 4,
            Wheel::Down => 5,
        };
        self.system.act(
            json!({"input":"wheel","direction":direction,"button":button,"clicks":clicks,"target":target,"aim":aim}),
            || (0..clicks).try_for_each(|_| x11.click(button)),
        )
    }

    pub fn press(&self, chord: impl Into<Chord>) -> Result<()> {
        let chord = chord.into();
        self.keyboard()?;
        let x11 = self.x11()?;
        self.system
            .act(json!({"input":"key","chord":chord}), || x11.chord(chord))
    }

    pub fn echo(
        &self,
        chord: impl Into<Chord>,
        region: Geometry,
        after: Option<&Echo>,
        spacing: super::settle::Owed,
    ) -> Result<Echo> {
        let chord = chord.into();
        let due = after.map_or_else(std::time::Instant::now, |echo| echo.sent + spacing.within());
        self.keyboard()?;
        let x11 = self.x11()?;
        self.system.act_by(
            json!({"input":"key","chord":chord,"watched":region}),
            due,
            || x11.echo(self.window, region, chord, ECHO_POLL, PATIENCE),
        )
    }

    pub fn type_text(&self, text: &str) -> Result<()> {
        self.keyboard()?;
        let x11 = self.x11()?;
        self.system
            .act(json!({"input":"type","text":text}), || x11.type_text(text))
    }

    pub fn type_by(&self, text: &str, due: std::time::Instant) -> Result<std::time::Instant> {
        self.keyboard()?;
        let x11 = self.x11()?;
        self.system
            .act_by(json!({"input":"type","text":text}), due, || {
                let sent = std::time::Instant::now();
                x11.type_text(text)?;
                Ok(sent)
            })
    }

    fn spot(&self, target: &Target) -> Result<Aim> {
        let mut covered = false;
        let spotted = self.wait_for(&target.to_string(), PATIENCE, |frame| {
            if let Err(error) = single(target, frame) {
                return Some(Err(error));
            }
            let found = region(frame, &target.find(frame)?.bounds);
            let avatar = (*target != Target::AVATAR)
                .then(|| Target::AVATAR.find(frame))
                .flatten()
                .map(|avatar| region(frame, &avatar.bounds));
            let columns = frame
                .elements
                .iter()
                .filter(|element| element.role == Role::PortalArea)
                .map(|element| region(frame, &element.bounds))
                .filter(|area| !inside(found, *area));
            let obstacles: Vec<Geometry> = columns.chain(avatar).collect();
            let at = clear_of(found, &obstacles);
            covered = at.is_none();
            Some(Ok(Aim {
                region: found,
                avatar,
                at: at?,
                sequence: frame.sequence,
            }))
        });
        match spotted {
            Err(error) if covered && error.is::<Unseen>() => {
                Err(Unseen(format!("{target} outside the avatar")).into())
            }
            Err(error) => Err(error),
            Ok(aim) => aim,
        }
    }

    fn reach(&self, target: &Target) -> Result<Aim> {
        let x11 = self.x11()?;
        poll(PATIENCE, GLANCE, true, || {
            let aim = self.spot(target)?;
            let (x, y) = self.on_screen(target, aim)?;
            self.system.act(
                json!({"input":"move","target":target,"aim":aim,"at":[x,y]}),
                || x11.move_to(x, y),
            )?;
            let found = self.spot(target)?;
            if found.still_under(aim.at) {
                self.pointer()?;
                return Ok(Some(aim));
            }
            self.system
                .record(json!({"event":"re-aim","target":target,"aimed":aim,"found":found}))?;
            Ok(None)
        })?
        .ok_or_else(|| Unseen(format!("{target} holding still under the pointer")).into())
    }

    fn on_screen(&self, target: &Target, aim: Aim) -> Result<(i16, i16)> {
        let x11 = self.x11()?;
        let window = x11.geometry(self.window)?;
        let point = (window.x + aim.at.0, window.y + aim.at.1);
        ensure!(
            contains(x11.extent()?, point),
            "{target} is drawn outside the owned display, at {point:?}"
        );
        Ok(point)
    }

    fn keyboard(&self) -> Result<()> {
        self.verify()?;
        ensure!(
            self.x11()?.focused()? == self.window,
            "Keyboard focus left the owned candidate"
        );
        Ok(())
    }

    fn pointer(&self) -> Result<()> {
        self.verify()?;
        let under = self.x11()?.under_pointer()?;
        ensure!(
            under == self.window,
            "Pointer left the owned candidate: {under}"
        );
        Ok(())
    }
}

pub(super) fn single(target: &Target, frame: &Frame) -> Result<()> {
    if target.ambiguous(frame) {
        return Err(Defect(format!(
            "the product draws {target} more than once, so there is no single control to aim at"
        ))
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_are_the_x11_numbers() {
        assert_eq!((PRIMARY, MIDDLE, SECONDARY), (1, 2, 3));
    }

    #[test]
    fn a_drag_moves_in_equal_steps_and_ends_on_its_destination() {
        let (from, to) = ((10, 300), (410, 290));
        let steps: Vec<_> = (0..=DRAG_STEPS).map(|step| along(from, to, step)).collect();
        assert_eq!(
            steps,
            [(10, 300), (110, 298), (210, 295), (310, 293), (410, 290)]
        );
        assert_eq!(along(to, from, DRAG_STEPS), from);
    }
}
