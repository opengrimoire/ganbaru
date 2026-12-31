//! UI Automation tells which text has the focus, and `SendInput` types into it.

#![allow(
    unsafe_code,
    reason = "Retained unsafe boundary; see docs/data/security/unsafe-rust.md."
)]

use crate::TypingError;
use crate::focus::{Focus, Moved, Place};
use crate::reading::{
    Control, Evidence, MAX_BEFORE_UNITS, Watch, before_caret, place_of, typed_units,
};
use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use ::windows::Win32::System::Variant::VT_BOOL;
use ::windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTextRange, IUIAutomationValuePattern, TextPatternRangeEndpoint_End,
    TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_DataItemControlTypeId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_IsReadOnlyAttributeId, UIA_TextPatternId,
    UIA_ValuePatternId,
};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU,
    VK_RWIN,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    GUI_CARETBLINKING, GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo,
};
use std::cell::RefCell;
use std::marker::PhantomData;
use std::time::{Duration, Instant};

/// How long an answer about the focus stays good enough. Each question reaches into another app.
const ANSWER_AGE: Duration = Duration::from_millis(150);
/// How long an app may take to answer one question.
const APP_TIMEOUT_MS: u32 = 1_000;

/// Types into the app that has the focus. It belongs to the thread that opened it.
pub struct SystemTextInput {
    seen: RefCell<Seen>,
    automation: IUIAutomation2,
    /// Dropped last, after every object that needs it.
    _com: Com,
}

#[derive(Default)]
struct Seen {
    watch: Watch,
    element: Option<IUIAutomationElement>,
    at: Option<Instant>,
    typed_at: Option<Instant>,
}

impl SystemTextInput {
    /// Prepares the calling thread to follow the focus.
    ///
    /// # Errors
    ///
    /// Fails when Windows does not start UI Automation.
    pub fn open() -> Result<Self, TypingError> {
        let com = Com::start()?;
        // SAFETY: COM runs on this thread while `com` lives. The class and the interface belong
        // together, and the returned interface owns its reference.
        let automation: IUIAutomation2 =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
                .map_err(failed)?;
        // SAFETY: The interface is live, and these setters take only plain values.
        unsafe {
            // Asking about an element must never move the focus of the user.
            automation.SetAutoSetFocus(false).map_err(failed)?;
            automation
                .SetConnectionTimeout(APP_TIMEOUT_MS)
                .map_err(failed)?;
            automation
                .SetTransactionTimeout(APP_TIMEOUT_MS)
                .map_err(failed)?;
        }
        Ok(Self {
            seen: RefCell::default(),
            automation,
            _com: com,
        })
    }

    /// The text that has the focus, as of a moment ago.
    pub fn focus(&self) -> Focus {
        let fresh = self
            .seen
            .borrow()
            .at
            .is_some_and(|at| at.elapsed() < ANSWER_AGE);
        if !fresh {
            self.look();
        }
        self.seen.borrow().watch.focus()
    }

    /// Types `text` when the caret is still where the write was planned for.
    ///
    /// # Errors
    ///
    /// Fails when the focus moved, or while the user holds a key that would turn the characters
    /// into shortcuts. The caller tries again later.
    pub fn write(&self, visit: u64, text: &str) -> Result<(), Moved> {
        if holds_shortcut_key() {
            return Err(Moved);
        }
        self.look();
        let focus = self.seen.borrow().watch.focus();
        if focus.visit != visit || focus.place != Place::Text {
            return Err(Moved);
        }
        let units = typed_units(text);
        if units.is_empty() {
            return Ok(());
        }
        let mut seen = self.seen.borrow_mut();
        if type_units(&units) == 0 {
            seen.watch.refuse();
            return Err(Moved);
        }
        // After a part of the characters arrived, a second try would repeat them.
        seen.watch.typed(text);
        seen.typed_at = Some(Instant::now());
        Ok(())
    }

    /// Asks Windows about the focus.
    fn look(&self) {
        // SAFETY: COM runs on this thread while `self` lives, and the call returns an owned
        // interface or an error.
        let element = unsafe { self.automation.GetFocusedElement() }.ok();
        let (place, before) = element.as_ref().map_or((Place::Nowhere, None), read);
        let mut seen = self.seen.borrow_mut();
        let same = match (&seen.element, &element) {
            (Some(last), Some(element)) => self.is_same(last, element),
            (None, None) => true,
            _ => false,
        };
        let since_typed = seen.typed_at.map(|at| at.elapsed());
        seen.watch.see(place, before, same, since_typed);
        seen.element = element;
        seen.at = Some(Instant::now());
    }

    fn is_same(&self, first: &IUIAutomationElement, second: &IUIAutomationElement) -> bool {
        // SAFETY: Both elements are live interfaces of this thread's COM apartment, and the call
        // only borrows them.
        unsafe { self.automation.CompareElements(first, second) }.is_ok_and(|same| same.as_bool())
    }
}

/// The identity of the window that has the focus, comparable with the handle of an own window.
pub fn foreground_window() -> Option<isize> {
    // SAFETY: The call takes no arguments and returns a borrowed identifier, which is never
    // dereferenced.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid()).then_some(window.0 as isize)
}

/// Whether words can be written into `element`, and the text before its caret.
fn read(element: &IUIAutomationElement) -> (Place, Option<String>) {
    // SAFETY: `element` is a live interface, and the getters return plain values.
    let (password, control) = unsafe {
        (
            element.CurrentIsPassword().ok(),
            element.CurrentControlType().ok(),
        )
    };
    let password = password.map(|password| password.as_bool());
    let control = match control {
        Some(id) if id == UIA_EditControlTypeId => Control::Edit,
        Some(id) if id == UIA_DocumentControlTypeId => Control::Document,
        Some(id) if id == UIA_DataItemControlTypeId => Control::Cell,
        _ => Control::Other,
    };
    // Nothing else is asked about a password.
    let readable = password == Some(false);
    let value = readable.then(|| value_read_only(element)).flatten();
    let text = readable.then(|| text_pattern(element)).flatten();
    let caret = text.as_ref().and_then(selection);
    let place = place_of(Evidence {
        control,
        password,
        value_read_only: value,
        caret_read_only: caret.as_ref().and_then(is_read_only),
        has_text: text.is_some(),
        has_caret: has_system_caret(),
    });
    let before = caret
        .filter(|_| place == Place::Text)
        .and_then(|caret| text_before(&caret));
    (place, before)
}

fn value_read_only(element: &IUIAutomationElement) -> Option<bool> {
    // SAFETY: `element` is live. The requested interface is the one of the pattern, so the returned
    // owned interface has the right type, and an absent pattern is an error.
    unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|value| value.CurrentIsReadOnly())
    }
    .ok()
    .map(|read_only| read_only.as_bool())
}

fn text_pattern(element: &IUIAutomationElement) -> Option<IUIAutomationTextPattern> {
    // SAFETY: As in `value_read_only`, the interface matches the pattern.
    unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }.ok()
}

/// The selected text, which is empty at a caret.
fn selection(text: &IUIAutomationTextPattern) -> Option<IUIAutomationTextRange> {
    // SAFETY: The pattern is live, the index is checked against the length, and every result is an
    // owned interface or an error.
    unsafe {
        let ranges = text.GetSelection().ok()?;
        (ranges.Length().ok()? > 0).then(|| ranges.GetElement(0).ok())?
    }
}

fn is_read_only(range: &IUIAutomationTextRange) -> Option<bool> {
    // SAFETY: The range is live, and the returned value owns and clears its content.
    let value = unsafe { range.GetAttributeValue(UIA_IsReadOnlyAttributeId) }.ok()?;
    // Mixed and unsupported answers have other types.
    if value.vt() != VT_BOOL {
        return None;
    }
    bool::try_from(&value).ok()
}

/// The characters before the caret, or before the selection that the typed words replace.
fn text_before(selection: &IUIAutomationTextRange) -> Option<String> {
    // SAFETY: Both ranges are live and belong to the same text. The calls move only the copy, and
    // the returned string owns its memory.
    let text = unsafe {
        let range = selection.Clone().ok()?;
        range
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                selection,
                TextPatternRangeEndpoint_Start,
            )
            .ok()?;
        range
            .MoveEndpointByUnit(
                TextPatternRangeEndpoint_Start,
                TextUnit_Character,
                -MAX_BEFORE_UNITS,
            )
            .ok()?;
        // A character has at most a few units.
        range.GetText(MAX_BEFORE_UNITS * 4).ok()?
    };
    Some(before_caret(&String::from_utf16_lossy(&text)))
}

/// Whether the window with the focus shows the caret of Windows, as old apps do.
fn has_system_caret() -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is writable for the call and states its size. Thread 0 means the one with the
    // focus, and Windows does not keep the pointer.
    let known = unsafe { GetGUIThreadInfo(0, &mut info) }.is_ok();
    known && (!info.hwndCaret.is_invalid() || info.flags.contains(GUI_CARETBLINKING))
}

/// Whether the user holds a key that turns typed characters into shortcuts.
fn holds_shortcut_key() -> bool {
    [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(|key| {
            // SAFETY: The call takes a plain key number and returns a plain value.
            let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
            // The highest bit tells that the key is down.
            state < 0
        })
}

/// Types UTF-16 units, whatever the keyboard layout. Returns how many key events Windows accepted.
fn type_units(units: &[u16]) -> u32 {
    let keys: Vec<INPUT> = units
        .iter()
        .flat_map(|&unit| {
            [
                unit_key(unit, KEYEVENTF_UNICODE),
                unit_key(unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
            ]
        })
        .collect();
    // SAFETY: Every entry is a complete keyboard input, the size is the one of the entries, and
    // Windows copies them before the call returns.
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) }
}

fn unit_key(unit: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// COM on this thread until it is dropped.
struct Com {
    /// COM belongs to the thread that started it.
    _thread: PhantomData<*const ()>,
}

impl Com {
    fn start() -> Result<Self, TypingError> {
        // SAFETY: The call takes no pointers. Each success, also when COM already ran here, is
        // paired with one `CoUninitialize` on this thread, because `Com` cannot leave it.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(failed)?;
        Ok(Self {
            _thread: PhantomData,
        })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: This balances the successful start on the same thread, after the interfaces of
        // its owner are released.
        unsafe { CoUninitialize() };
    }
}

fn failed(error: ::windows::core::Error) -> TypingError {
    TypingError::Failed(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focus_can_be_followed_and_closed() {
        let text = SystemTextInput::open().expect("UI Automation starts");
        let visit = text.focus().visit;
        assert_eq!(text.write(visit + 1, "nothing"), Err(Moved));
    }

    #[test]
    fn a_unit_is_typed_as_a_character_without_a_key() {
        let key = unit_key(0x00ed, KEYEVENTF_UNICODE);
        assert_eq!(key.r#type, INPUT_KEYBOARD);
        // SAFETY: `unit_key` initialized the keyboard member.
        let input = unsafe { key.Anonymous.ki };
        assert_eq!((input.wVk.0, input.wScan), (0, 0x00ed));
    }
}
