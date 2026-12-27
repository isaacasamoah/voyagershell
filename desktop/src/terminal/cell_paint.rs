use super::screen::Cell;

fn faint(
    foreground: libghostty_vt::style::RgbColor,
    background: libghostty_vt::style::RgbColor,
) -> libghostty_vt::style::RgbColor {
    let blend = |fg: u8, bg: u8| ((u16::from(fg) + u16::from(bg)) / 2) as u8;
    libghostty_vt::style::RgbColor {
        r: blend(foreground.r, background.r),
        g: blend(foreground.g, background.g),
        b: blend(foreground.b, background.b),
    }
}

pub(super) fn cell_colors(
    cell: &Cell,
) -> (
    libghostty_vt::style::RgbColor,
    libghostty_vt::style::RgbColor,
) {
    let foreground = if cell.style.faint {
        faint(cell.foreground, cell.background)
    } else {
        cell.foreground
    };
    (foreground, cell.background)
}

pub(super) fn paint_colors(
    cell: &Cell,
    selected: bool,
    cursor: Option<(libghostty_vt::render::Cursor, usize)>,
    cursor_color: libghostty_vt::style::RgbColor,
) -> (
    libghostty_vt::style::RgbColor,
    libghostty_vt::style::RgbColor,
) {
    let (mut foreground, mut background) = cell_colors(cell);
    if selected {
        let blend =
            |selected: u16, current: u8| ((selected * 136 + u16::from(current) * 119) / 255) as u8;
        background = libghostty_vt::style::RgbColor {
            r: blend(0x53, background.r),
            g: blend(0x50, background.g),
            b: blend(0x6a, background.b),
        };
    }
    if cursor.is_some_and(|(cursor, offset)| {
        offset == 0 && cursor.visual_style == libghostty_vt::render::CursorVisualStyle::Block
    }) {
        foreground = background;
        background = cursor_color;
    }
    (foreground, background)
}

pub(super) fn cursor_offset(
    cursor: libghostty_vt::render::Cursor,
    x: usize,
    y: usize,
    wide: libghostty_vt::screen::CellWide,
) -> Option<usize> {
    let point = cursor.viewport?;
    if usize::from(point.y) != y {
        return None;
    }
    let column = usize::from(point.x);
    if column == x {
        Some(0)
    } else if point.at_wide_tail && wide == libghostty_vt::screen::CellWide::Wide && column == x + 1
    {
        Some(1)
    } else {
        None
    }
}
