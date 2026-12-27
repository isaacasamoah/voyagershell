use super::Pane;
use gpui::{Bounds, ClipboardItem, Context, EntityInputHandler, Pixels, UTF16Selection, Window};
use std::ops::Range;

impl EntityInputHandler for Pane {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (bytes, units) = self.composition.range(range);
        *adjusted = Some(units);
        Some(self.composition.text[bytes].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.composition.selection.clone(),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composition.text.is_empty()).then(|| 0..self.composition.text.encode_utf16().count())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composition.clear();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            if let Err(error) = self.paste_text(&text) {
                self.status = format!("Paste: {error:#}");
            }
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.len() > voyager_app::core::MAX_INPUT_BYTES {
            self.status = "Composition exceeds 64 KiB".into();
        } else if let Err(error) = self.send(text.as_bytes().to_vec()) {
            self.status = format!("Input: {error:#}");
        }
        self.composition.clear();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.composition.mark(range, text, selected) {
            self.status = format!("Input: {error:#}");
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let bounds = self.bounds.get()?;
        let cursor = self.grid.as_ref()?.cursor?.viewport?;
        let bytes = self.composition.range(range).0;
        let prefix = &self.composition.text[..bytes.start];
        let offset = window
            .text_system()
            .shape_line(
                prefix.to_owned().into(),
                gpui::px(13.),
                &[gpui::TextRun {
                    len: prefix.len(),
                    font: gpui::font(self.font_family.clone()),
                    ..Default::default()
                }],
                None,
            )
            .width;
        Some(Bounds::new(
            bounds.origin
                + gpui::point(
                    self.cell_width * f32::from(cursor.x) + offset,
                    self.cell_height * cursor.y as f32,
                ),
            gpui::size(self.cell_width, self.cell_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
