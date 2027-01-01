//! The window that says why the app opened no vault.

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
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .p_8()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x1f2328))
            .child(div().text_lg().child("Ganbaru did not start"))
            .child(
                div()
                    .id("refusal")
                    .max_w(px(480.))
                    .text_center()
                    .child(self.message.clone()),
            )
    }
}
