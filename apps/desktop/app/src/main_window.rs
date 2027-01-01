//! The main window.

use crate::appearance::{Icon, ToHsla, icon, theme, window_surface};
use crate::services::{ExitCause, ExitOwner, Held, Services};
use crate::shortcuts::main_key;
use gpui_kit::*;

actions!(ganbaru, [Quit]);

/// Binds the shortcuts that work in every place of the app.
pub fn bind_keys(cx: &mut App) {
    // The Quick notes shortcut of this app is the main key with Q.
    cx.bind_keys([KeyBinding::new(main_key!("shift-q"), Quit, None)]);
    cx.on_action(|_: &Quit, cx| Services::request_exit(ExitCause::Person, cx));
}

/// The root view of the main window.
pub struct MainWindow {
    input: Input,
    _observers: [Subscription; 2],
}

/// Whether the window takes input.
enum Input {
    Open,
    /// The app waits for the last writes, and a new edit would be lost.
    Blocked {
        focused: Option<FocusHandle>,
    },
}

impl MainWindow {
    /// Hands every way to close the window to the exit owner, and starts the timed work of the
    /// services after the first frame.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        window.on_window_should_close(cx, |_, cx| {
            Services::request_exit(ExitCause::Person, cx);
            // The exit owner quits after the last write, and the window stays until then.
            false
        });
        let host = Services::of(cx).host().clone();
        window.on_next_frame(move |_, _| host.start_timers());
        let exit = Services::of(cx).exit().clone();
        Self {
            input: Input::Open,
            _observers: [
                cx.observe_in(&exit, window, Self::follow_exit),
                cx.observe_window_activation(window, |_, window, cx| {
                    if window.is_window_active() {
                        Services::of(cx).host().wake_timers();
                    }
                }),
            ],
        }
    }

    /// Takes the keyboard away while the app ends, and gives it back when the app continues.
    fn follow_exit(
        &mut self,
        exit: Entity<ExitOwner>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (&self.input, exit.read(cx).is_ending()) {
            (Input::Open, true) => {
                self.input = Input::Blocked {
                    focused: window.focused(cx),
                };
                window.blur(cx);
            }
            (Input::Blocked { focused }, false) => {
                if let Some(focused) = focused {
                    window.focus(focused, cx);
                }
                self.input = Input::Open;
            }
            (Input::Open, false) | (Input::Blocked { .. }, true) => {}
        }
        cx.notify();
    }
}

impl Render for MainWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let held = Services::of(cx)
            .exit()
            .read(cx)
            .held()
            .map(|held| match held {
                Held::Edit(reason) => reason.clone(),
                Held::SaveFailed => "The last change could not be saved.".into(),
            });
        let blocked = matches!(self.input, Input::Blocked { .. });
        let icons = [Icon::CalendarDays, Icon::Search, Icon::Settings];
        window_surface(cx)
            .flex()
            .flex_col()
            .gap_4()
            .p_8()
            .child(div().text_lg().child("Ganbaru"))
            .child(div().flex().gap_2().children(
                icons.map(|name| {
                    icon(name, 18.).text_color(theme(cx).tokens.muted_foreground.hsla())
                }),
            ))
            .child(
                div().flex().flex_wrap().gap_1().children(
                    theme(cx)
                        .event_palette
                        .map(|color| div().size_4().rounded_sm().bg(color.hsla())),
                ),
            )
            .children(held.map(|reason| div().id("exit-held").child(reason)))
            .children(blocked.then(|| div().absolute().inset_0().occlude()))
    }
}

#[cfg(test)]
mod tests {
    // A glob import of GPUI would replace the `test` attribute of the language here.
    use super::{MainWindow, bind_keys};
    use crate::appearance;
    use crate::backend::Backend;
    use crate::services::{Services, connect};
    use crate::shortcuts::main_key;
    use crate::test_support::TestDevice;
    use gpui_kit::{TestAppContext, VisualTestContext};

    /// A main window over real services.
    fn open<'a>(
        device: &TestDevice,
        cx: &'a mut TestAppContext,
    ) -> (Backend, &'a mut VisualTestContext) {
        let (receivers, connections) = connect();
        let backend = device.start_with(receivers).expect("start the services");
        cx.update(|cx| {
            gpui_kit::init(cx);
            appearance::install(None, cx).expect("load the font");
            bind_keys(cx);
            Services::install(
                backend.bridge().clone(),
                backend.host().clone(),
                connections,
                cx,
            );
        });
        let (_, cx) = cx.add_window_view(MainWindow::new);
        (backend, cx)
    }

    fn is_ending(cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| Services::of(cx).exit().read(cx).is_ending())
    }

    /// Ends the services like the end of the process does.
    fn close(backend: Backend, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            cx.remove_global::<Services>();
        });
        backend.finish();
    }

    #[gpui_kit::test]
    fn the_close_button_leaves_the_end_to_the_exit_owner(cx: &mut TestAppContext) {
        let device = TestDevice::new();
        let (backend, cx) = open(&device, cx);
        assert!(!is_ending(cx));
        assert!(!cx.simulate_close());
        assert!(is_ending(cx));
        close(backend, cx);
    }

    #[gpui_kit::test]
    fn the_shortcut_ends_the_app(cx: &mut TestAppContext) {
        let device = TestDevice::new();
        let (backend, cx) = open(&device, cx);
        cx.simulate_keystrokes(main_key!("q"));
        assert!(!is_ending(cx));
        cx.simulate_keystrokes(main_key!("shift-q"));
        assert!(is_ending(cx));
        close(backend, cx);
    }
}
