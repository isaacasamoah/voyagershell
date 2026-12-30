use anyhow::{Context as _, Result, bail};
use gpui::{App, Window, rgb};
use gpui_base::{ColorTokens, ThemeAppearance};
use gpui_shell::HostValue;
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct Theme {
    background: String,
    foreground: String,
    muted: String,
    #[serde(default = "accent")]
    accent: String,
}

fn accent() -> String {
    "#c4b5fd".into()
}

pub(crate) fn theme(bytes: &[u8]) -> Result<Theme> {
    let value: Theme = serde_json::from_slice(bytes).context("Parsing theme")?;
    for (key, color) in [
        ("background", &value.background),
        ("foreground", &value.foreground),
        ("muted", &value.muted),
        ("accent", &value.accent),
    ] {
        if color.len() != 7
            || !color.starts_with('#')
            || !color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            bail!("Theme {key} must be a six-digit color");
        }
    }
    Ok(value)
}

pub(crate) fn apply_theme(value: &Theme, window: &mut Window, cx: &mut App) -> Result<()> {
    let parse = |color: &str| u32::from_str_radix(&color[1..], 16);
    let background = rgb(parse(&value.background)?).into();
    let foreground = rgb(parse(&value.foreground)?).into();
    let muted = rgb(parse(&value.muted)?).into();
    let base = gpui_base::Theme::global_mut(cx);
    base.appearance = ThemeAppearance::Dark;
    base.tokens.colors = ColorTokens::dark();
    base.tokens.colors.background = background;
    base.tokens.colors.surface = background;
    base.tokens.colors.foreground = foreground;
    base.tokens.colors.surface_foreground = foreground;
    base.tokens.colors.muted_foreground = muted;
    base.tokens.colors.border = muted;
    window.refresh();
    Ok(())
}

pub(crate) fn projection(value: &Theme) -> HostValue {
    HostValue::Object(vec![
        (
            "background".into(),
            HostValue::from(value.background.clone()),
        ),
        (
            "foreground".into(),
            HostValue::from(value.foreground.clone()),
        ),
        ("muted".into(), HostValue::from(value.muted.clone())),
        ("accent".into(), HostValue::from(value.accent.clone())),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_accepts_colors_and_reports_json_errors() {
        assert!(
            theme(br##"{"background":"#111316","foreground":"#d4d5dc","muted":"#878994"}"##)
                .is_ok()
        );
        assert!(
            theme(br##"{"background":"#bad","foreground":"#d4d5dc","muted":"#878994"}"##).is_err()
        );
        let error = theme(b"{ broken").err().expect("invalid JSON");
        assert!(format!("{error:#}").contains("line 1"));
    }
}
