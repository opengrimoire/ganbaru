//! The window that says why the app opened no vault.

use crate::appearance::{ToHsla, tokens, window_surface};
use gpui_kit::*;

/// Shows `message` in place of the app.
pub struct RefusalWindow {
    message: SharedString,
}

impl RefusalWindow {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Render for RefusalWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window_surface(cx)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .p_8()
            .child(div().text_lg().child("Ganbaru did not start"))
            .child(
                div()
                    .id("refusal")
                    .max_w(px(480.))
                    .text_center()
                    .text_color(tokens(cx).muted_foreground.hsla())
                    .child(self.message.clone()),
            )
    }
}
