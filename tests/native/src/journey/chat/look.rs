use crate::audio::voice::drawn_chat_lines;
use crate::inspection::{self, Target};
use crate::native::{Native, Seen};
use crate::x11::Pixels;
use anyhow::{Context as _, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use voyager_contract::inspection::{Rect, Role};

const PANEL: [u8; 3] = [0x16, 0x18, 0x1c];
const EXTRA_LINE: f32 = 15.0;
const EDGE: f32 = 1.0;
const MOST: f64 = 0.98;
const SOME: f64 = 0.02;
const PANEL_REACH: u8 = 2;
const OUTLINE_STEP: u8 = 6;
const INK_STEP: u8 = 60;
const BORDER: f32 = 1.0;
const GUTTER: f32 = 3.0;
const PADDING: f32 = 12.0;
const ENDING: f32 = 8.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    pub text: String,
    pub bounds: Rect,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Layout {
    pub scale: f32,
    pub window: Rect,
    pub messages: Rect,
    pub composer: Rect,
    pub send: Rect,
    pub lines: Vec<Line>,
}

pub struct Sight {
    pub layout: Layout,
    pixels: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Share(f64);

impl Share {
    pub fn mostly(self) -> bool {
        self.0 >= MOST
    }

    pub fn some(self) -> bool {
        self.0 >= SOME
    }
}

impl Layout {
    pub fn of(seen: &Seen) -> Option<Self> {
        let rect = |target: &Target| target.find(seen.frame).map(|element| element.bounds);
        let lines = drawn_chat_lines(&seen.frame.elements)
            .into_iter()
            .filter_map(|(key, text)| {
                let element = seen
                    .frame
                    .elements
                    .iter()
                    .find(|element| element.role == Role::ChatMessage && element.key == key)?;
                Some(Line {
                    text,
                    bounds: element.bounds,
                })
            })
            .collect();
        Some(Self {
            scale: seen.frame.window.scale,
            window: Rect {
                x: 0.0,
                y: 0.0,
                width: seen.frame.window.width,
                height: seen.frame.window.height,
            },
            messages: rect(&Target::CHAT_MESSAGES)?,
            composer: rect(&Target::CHAT_COMPOSER)?,
            send: rect(&Target::CHAT_SEND)?,
            lines,
        })
    }

    pub fn line(&self, text: &str) -> Option<&Line> {
        self.lines.iter().find(|line| line.text == text)
    }

    pub fn stacked(&self) -> bool {
        within(&self.messages, &self.window)
            && within(&self.composer, &self.window)
            && self.messages.y + self.messages.height <= self.composer.y + EDGE
            && within(&self.send, &self.composer)
    }

    pub fn ends_the_area(&self, line: &Line) -> bool {
        let bottom = line.bounds.y + line.bounds.height;
        let edge = self.messages.y + self.messages.height;
        bottom <= edge - EDGE && bottom >= edge - ENDING
    }
}

pub fn taller_than(line: &Line, other: &Line) -> bool {
    line.bounds.height >= other.bounds.height + EXTRA_LINE
}

fn within(inner: &Rect, outer: &Rect) -> bool {
    inner.x >= outer.x - EDGE
        && inner.y >= outer.y - EDGE
        && inner.x + inner.width <= outer.x + outer.width + EDGE
        && inner.y + inner.height <= outer.y + outer.height + EDGE
}

pub fn sight(native: &Native, expected: &str, ready: impl Fn(&Layout) -> bool) -> Result<Sight> {
    native
        .watch(|native| {
            let before = native.settle(expected, Layout::of, &ready)?;
            let pixels = native.window_look()?;
            let after = native.observe(expected, Layout::of)?;
            Ok((before == after).then_some(Sight {
                layout: before,
                pixels,
            }))
        })?
        .with_context(|| format!("The chat never held still for a capture of {expected}"))
}

impl Sight {
    pub fn keep(&self, native: &Native, name: &str) -> Result<()> {
        native.keep(name, &self.pixels)
    }

    fn colours(&self, rect: Rect) -> Vec<[u8; 3]> {
        let area = inspection::scaled(self.layout.scale, &rect);
        self.pixels
            .rows()
            .skip(usize::try_from(area.y).unwrap_or(0))
            .take(usize::from(area.height))
            .flat_map(|row| {
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .skip(usize::try_from(area.x).unwrap_or(0))
                    .take(usize::from(area.width))
            })
            .map(|pixel| [pixel[2], pixel[1], pixel[0]])
            .collect()
    }

    pub fn composer_outlined(&self) -> Share {
        let composer = self.layout.composer;
        let across = |y: f32, height: f32| Rect {
            x: composer.x + composer.width / 4.0,
            y,
            width: composer.width / 2.0,
            height,
        };
        let outside = ground(&self.colours(across(composer.y - BORDER - GUTTER, 1.0)));
        let border = self.colours(across(composer.y - BORDER, BORDER));
        share(&border, |colour| {
            outside.is_some_and(|outside| apart(colour, &outside, OUTLINE_STEP))
        })
    }

    pub fn margin_clear(&self) -> Share {
        let rect = Rect {
            x: self.layout.messages.x + EDGE,
            y: self.layout.messages.y,
            width: PADDING - 2.0 * EDGE,
            height: self.layout.composer.y + self.layout.composer.height - self.layout.messages.y,
        };
        share(&self.colours(rect), |colour| {
            !apart(colour, &PANEL, PANEL_REACH)
        })
    }

    pub fn inked(&self, rect: Rect) -> Share {
        let colours = self.colours(rect);
        let ground = ground(&colours);
        share(&colours, |colour| {
            ground.is_some_and(|ground| apart(colour, &ground, INK_STEP))
        })
    }
}

fn apart(left: &[u8; 3], right: &[u8; 3], step: u8) -> bool {
    left.iter()
        .zip(right)
        .any(|(left, right)| left.abs_diff(*right) >= step)
}

fn ground(colours: &[[u8; 3]]) -> Option<[u8; 3]> {
    let mut counts = BTreeMap::new();
    for colour in colours {
        *counts.entry(*colour).or_insert(0usize) += 1;
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(colour, _)| colour)
}

fn share(colours: &[[u8; 3]], hit: impl Fn(&[u8; 3]) -> bool) -> Share {
    let hits = colours.iter().filter(|colour| hit(colour)).count();
    Share(hits as f64 / colours.len().max(1) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::x11::Geometry;

    const SIDE: u16 = 100;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn layout() -> Layout {
        Layout {
            scale: 1.0,
            window: rect(0.0, 0.0, 100.0, 100.0),
            messages: rect(10.0, 10.0, 80.0, 50.0),
            composer: rect(10.0, 64.0, 80.0, 20.0),
            send: rect(72.0, 66.0, 16.0, 16.0),
            lines: Vec::new(),
        }
    }

    fn drawn(layout: Layout, paint: impl Fn(usize, usize) -> [u8; 3]) -> Sight {
        let mut bgrx = Vec::new();
        for y in 0..usize::from(SIDE) {
            for x in 0..usize::from(SIDE) {
                let [red, green, blue] = paint(x, y);
                bgrx.extend([blue, green, red, 255]);
            }
        }
        let region = Geometry {
            x: 0,
            y: 0,
            width: SIDE,
            height: SIDE,
        };
        Sight {
            layout,
            pixels: Pixels::new(region, bgrx),
        }
    }

    #[test]
    fn the_chat_is_stacked_only_while_the_composer_sits_inside_the_window_below_the_messages() {
        assert!(layout().stacked());
        let pushed = Layout {
            composer: rect(10.0, 90.0, 60.0, 20.0),
            send: rect(72.0, 92.0, 16.0, 16.0),
            ..layout()
        };
        assert!(!pushed.stacked());
        let covered = Layout {
            messages: rect(10.0, 10.0, 80.0, 70.0),
            ..layout()
        };
        assert!(!covered.stacked());
        let loose = Layout {
            send: rect(72.0, 66.0, 40.0, 16.0),
            ..layout()
        };
        assert!(!loose.stacked());
    }

    #[test]
    fn a_line_ends_the_area_only_when_the_area_stops_just_after_it() {
        let at = |top: f32, height: f32| Line {
            text: String::new(),
            bounds: rect(10.0, top, 80.0, height),
        };
        let chat = layout();
        assert!(chat.ends_the_area(&at(10.0, 46.0)));
        assert!(!chat.ends_the_area(&at(10.0, 50.0)));
        assert!(!chat.ends_the_area(&at(10.0, 30.0)));
        assert!(taller_than(&at(0.0, 60.0), &at(0.0, 40.0)));
        assert!(!taller_than(&at(0.0, 50.0), &at(0.0, 40.0)));
    }

    #[test]
    fn the_composer_is_outlined_only_when_its_top_edge_differs_from_the_colour_above_it() {
        let ground = [20, 22, 25];
        let plain = drawn(layout(), |_, _| ground);
        assert!(!plain.composer_outlined().mostly());
        let outlined = drawn(layout(), |_, y| if y == 63 { [40, 42, 45] } else { ground });
        assert!(outlined.composer_outlined().mostly());
        let faint = drawn(layout(), |_, y| if y == 63 { [22, 24, 27] } else { ground });
        assert!(!faint.composer_outlined().mostly());
    }

    #[test]
    fn the_margin_is_clear_only_in_the_panels_colour() {
        assert!(drawn(layout(), |_, _| PANEL).margin_clear().mostly());
        assert!(!drawn(layout(), |_, _| [17, 19, 22]).margin_clear().mostly());
        let spotted = drawn(layout(), |x, y| {
            if (x + y) % 2 == 0 {
                PANEL
            } else {
                [212, 213, 220]
            }
        });
        assert!(!spotted.margin_clear().mostly());
    }

    #[test]
    fn ink_is_what_differs_strongly_from_the_ground_it_is_drawn_on() {
        let line = Line {
            text: String::new(),
            bounds: rect(10.0, 30.0, 60.0, 20.0),
        };
        let bare = drawn(layout(), |_, _| PANEL);
        assert!(!bare.inked(line.bounds).some());
        let written = drawn(layout(), |x, y| {
            if (40..46).contains(&y) && x % 3 == 0 {
                [212, 213, 220]
            } else {
                PANEL
            }
        });
        assert!(written.inked(line.bounds).some());
        let faded = drawn(layout(), |x, y| {
            if (40..46).contains(&y) && x % 3 == 0 {
                [40, 42, 46]
            } else {
                PANEL
            }
        });
        assert!(!faded.inked(line.bounds).some());
    }
}
