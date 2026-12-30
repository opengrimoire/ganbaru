//! What the engine knows about the text that has the focus.

use crate::wire;

/// Most characters before the caret that are kept.
const MAX_BEFORE: usize = 64;

/// The kind of text that has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// No text has the focus.
    Nowhere,
    /// Words can be written.
    Text,
    /// A password or a PIN, where nothing is ever written.
    Secret,
}

/// The text that has the focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    pub place: Place,
    /// The characters before the caret, when the app of the text tells them.
    pub before: Option<String>,
    /// Counts how often the pending words became final or the caret went elsewhere. A write that
    /// was planned for another visit does not happen.
    pub visit: u64,
}

/// The focus or the caret changed since the write was planned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved;

/// What happens in the session while it writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypingEvent {
    /// Another text or no text has the focus, or the caret went elsewhere.
    FocusChanged,
    /// The user pressed Escape in the text.
    Escape,
    /// Another input method took over, or the service went away. Nothing can be written.
    Lost,
}

/// What the engine does with a key press.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// The key belongs to the app.
    Pass,
    /// The pending words become final before the key reaches the app.
    Keep(String),
    /// The key stops the dictation.
    Stop,
}

/// The state behind the engine.
#[derive(Debug, Default)]
pub struct State {
    focused: bool,
    secret: bool,
    before: Option<String>,
    visit: u64,
    /// The pending words the text shows.
    pending: String,
    /// The user takes the input method back, so losing it is expected.
    pub closing: bool,
    lost: bool,
}

impl State {
    pub fn focus(&self) -> Focus {
        Focus {
            place: match (self.focused && !self.lost, self.secret) {
                (false, _) => Place::Nowhere,
                (true, false) => Place::Text,
                (true, true) => Place::Secret,
            },
            before: self.before.clone(),
            visit: self.visit,
        }
    }

    /// A text got the focus, or the context that stands for no text did.
    pub fn focus_in(&mut self, client: Option<&str>) {
        self.leave();
        self.focused = client != Some(wire::NO_CLIENT);
        self.before = None;
    }

    pub fn focus_out(&mut self) {
        self.leave();
        self.focused = false;
        self.before = None;
    }

    /// The service commits the pending words when the text loses the focus or is reset.
    pub fn leave(&mut self) {
        self.visit += 1;
        self.pending.clear();
    }

    pub fn content_type(&mut self, purpose: u32) {
        self.secret = matches!(purpose, wire::PURPOSE_PASSWORD | wire::PURPOSE_PIN);
    }

    pub fn surrounding(&mut self, text: &str, cursor: u32, anchor: u32) {
        let end = usize::try_from(cursor.min(anchor)).unwrap_or(usize::MAX);
        let before: Vec<char> = text.chars().take(end).collect();
        self.before = Some(last_characters(&before));
    }

    pub fn key(&mut self, symbol: u32, state: u32) -> KeyAction {
        if state & wire::RELEASED != 0 || is_modifier(symbol) {
            return KeyAction::Pass;
        }
        if symbol == wire::KEY_ESCAPE && state & wire::MODIFIERS == 0 {
            return KeyAction::Stop;
        }
        let pending = std::mem::take(&mut self.pending);
        self.leave();
        if pending.is_empty() {
            KeyAction::Pass
        } else {
            KeyAction::Keep(pending)
        }
    }

    /// Accepts a write planned for `visit`, unless the caret went elsewhere since.
    pub fn write(&mut self, visit: u64, commit: &str, pending: &str) -> Result<(), Moved> {
        if visit != self.visit || self.focus().place != Place::Text {
            return Err(Moved);
        }
        if !commit.is_empty()
            && let Some(before) = &mut self.before
        {
            before.push_str(commit);
            let characters: Vec<char> = before.chars().collect();
            *before = last_characters(&characters);
        }
        pending.clone_into(&mut self.pending);
        Ok(())
    }

    /// Whether the text shows pending words.
    pub fn shows_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Records that nothing can be written any more. Returns whether the owner has to know.
    pub fn lose(&mut self) -> bool {
        let news = !self.lost && !self.closing;
        self.lost = true;
        self.leave();
        news
    }
}

fn last_characters(characters: &[char]) -> String {
    characters[characters.len().saturating_sub(MAX_BEFORE)..]
        .iter()
        .collect()
}

/// Shift, Control, Caps Lock, Meta, Alt, Super, and Hyper, and the level and group shifts.
fn is_modifier(symbol: u32) -> bool {
    matches!(symbol, 0xffe1..=0xffee | 0xfe01..=0xfe13 | 0xff7e | 0xff7f)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn focused() -> State {
        let mut state = State::default();
        state.focus_in(Some("gnome-shell"));
        state
    }

    #[test]
    fn only_a_text_that_is_no_password_takes_words() {
        let mut state = State::default();
        assert_eq!(state.focus().place, Place::Nowhere);
        state.focus_in(Some("fake"));
        assert_eq!(state.focus().place, Place::Nowhere);
        state.focus_in(None);
        assert_eq!(state.focus().place, Place::Text);
        for purpose in [wire::PURPOSE_PASSWORD, wire::PURPOSE_PIN] {
            state.content_type(purpose);
            assert_eq!(state.focus().place, Place::Secret);
            let visit = state.focus().visit;
            assert_eq!(state.write(visit, "secret", ""), Err(Moved));
        }
        state.content_type(0);
        let visit = state.focus().visit;
        assert_eq!(state.write(visit, "hola", ""), Ok(()));
        state.focus_out();
        assert_eq!(state.focus().place, Place::Nowhere);
    }

    #[test]
    fn a_write_planned_before_the_caret_moved_does_not_happen() {
        let mut state = focused();
        let visit = state.focus().visit;
        state.leave();
        assert_eq!(state.write(visit, "", "hola"), Err(Moved));
        assert!(!state.shows_pending());
    }

    #[test]
    fn a_key_keeps_the_pending_words_and_reaches_the_app() {
        let mut state = focused();
        let visit = state.focus().visit;
        state.write(visit, "", " hola").expect("writes");
        assert_eq!(state.key(0xffe1, 0), KeyAction::Pass);
        assert_eq!(state.key(u32::from(b'a'), wire::RELEASED), KeyAction::Pass);
        assert!(state.shows_pending());
        assert_eq!(
            state.key(u32::from(b'a'), 0),
            KeyAction::Keep(" hola".into())
        );
        assert_ne!(state.focus().visit, visit);
        assert_eq!(state.key(u32::from(b'b'), 0), KeyAction::Pass);
    }

    #[test]
    fn escape_alone_stops() {
        let mut state = focused();
        assert_eq!(state.key(wire::KEY_ESCAPE, 1 << 3), KeyAction::Pass);
        assert_eq!(state.key(wire::KEY_ESCAPE, wire::RELEASED), KeyAction::Pass);
        // Num Lock is not a modifier the user holds.
        assert_eq!(state.key(wire::KEY_ESCAPE, 1 << 4), KeyAction::Stop);
    }

    #[test]
    fn the_text_before_the_caret_or_the_selection_is_kept_up_to_a_limit() {
        let mut state = focused();
        assert_eq!(state.focus().before, None);
        state.surrounding("¿Qué tal?", 4, 9);
        assert_eq!(state.focus().before.as_deref(), Some("¿Qué"));
        let visit = state.focus().visit;
        state.write(visit, &"á".repeat(200), "").expect("writes");
        assert_eq!(state.focus().before, Some("á".repeat(MAX_BEFORE)));
        state.focus_out();
        assert_eq!(state.focus().before, None);
    }

    #[test]
    fn losing_the_input_method_is_news_once_and_never_while_closing() {
        let mut state = focused();
        assert!(state.lose());
        assert!(!state.lose());
        assert_eq!(state.focus().place, Place::Nowhere);
        let mut state = focused();
        state.closing = true;
        assert!(!state.lose());
    }
}
