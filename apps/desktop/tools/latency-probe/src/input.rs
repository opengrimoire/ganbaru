//! Sends input through XTEST, which reaches a window the way a real device does.

use std::error::Error;
use std::str::FromStr;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ClientMessageEvent, ConnectionExt as _, EventMask,
    InputFocus, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT, MapState,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

const BUTTON_LEFT: u8 = 1;
const WHEEL_UP: u8 = 4;
const WHEEL_DOWN: u8 = 5;

/// A key with the modifiers that stay down around it, such as `ctrl+shift+1`.
#[derive(Debug, PartialEq)]
pub struct Shortcut {
    /// Keysyms in press order, with the key itself last.
    keysyms: Vec<u32>,
}

impl FromStr for Shortcut {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let keysyms = text
            .split('+')
            .map(|name| keysym(name).ok_or_else(|| format!("unknown key {name:?} in {text:?}")))
            .collect::<Result<_, _>>()?;
        Ok(Self { keysyms })
    }
}

/// The keysym of a key name. Letters and digits are their own Latin-1 code.
fn keysym(name: &str) -> Option<u32> {
    let mut characters = name.chars();
    match (name, characters.next(), characters.next()) {
        ("ctrl", ..) => Some(0xffe3),
        ("shift", ..) => Some(0xffe1),
        ("alt", ..) => Some(0xffe9),
        ("tab", ..) => Some(0xff09),
        ("pageup", ..) => Some(0xff55),
        ("pagedown", ..) => Some(0xff56),
        (_, Some(only), None) if only.is_ascii_graphic() => {
            Some(u32::from(only.to_ascii_lowercase()))
        }
        _ => None,
    }
}

/// The keyboard and the pointer of the display.
pub struct Seat {
    connection: RustConnection,
    root: u32,
    first_keycode: u8,
    keysyms_per_keycode: usize,
    keysyms: Vec<u32>,
}

impl Seat {
    /// Connects to the display in `DISPLAY` and reads its keyboard.
    pub fn connect() -> Result<Self, Box<dyn Error>> {
        let (connection, screen) = x11rb::connect(None)?;
        connection.xtest_get_version(2, 2)?.reply()?;
        let setup = connection.setup();
        let root = setup.roots[screen].root;
        let first_keycode = setup.min_keycode;
        let count = setup.max_keycode - first_keycode + 1;
        let mapping = connection
            .get_keyboard_mapping(first_keycode, count)?
            .reply()?;
        Ok(Self {
            root,
            first_keycode,
            keysyms_per_keycode: usize::from(mapping.keysyms_per_keycode),
            keysyms: mapping.keysyms,
            connection,
        })
    }

    /// The visible top-level window with the most area.
    pub fn largest_window(&self) -> Result<u32, Box<dyn Error>> {
        let mut largest = None;
        for window in self.connection.query_tree(self.root)?.reply()?.children {
            let attributes = self.connection.get_window_attributes(window)?.reply()?;
            if attributes.map_state != MapState::VIEWABLE {
                continue;
            }
            let geometry = self.connection.get_geometry(window)?.reply()?;
            let area = u32::from(geometry.width) * u32::from(geometry.height);
            if largest.is_none_or(|(most, _)| area > most) {
                largest = Some((area, window));
            }
        }
        largest
            .map(|(_, window)| window)
            .ok_or_else(|| "the display has no visible window".into())
    }

    /// Moves the pointer to a place inside a window.
    pub fn point_at(&self, window: u32, x: i16, y: i16) -> Result<(), Box<dyn Error>> {
        let place = self
            .connection
            .translate_coordinates(window, self.root, x, y)?
            .reply()?;
        self.connection
            .xtest_fake_input(
                MOTION_NOTIFY_EVENT,
                0,
                0,
                self.root,
                place.dst_x,
                place.dst_y,
                0,
            )?
            .check()?;
        Ok(())
    }

    /// Clicks with the left button.
    pub fn click(&self) -> Result<(), Box<dyn Error>> {
        self.press_button(BUTTON_LEFT)
    }

    /// Gives the keyboard to a window when no other window has it, like a window manager does.
    pub fn focus_if_nobody_has(&self, window: u32) -> Result<(), Box<dyn Error>> {
        let focus = self.connection.get_input_focus()?.reply()?.focus;
        if focus == x11rb::NONE || focus == u32::from(InputFocus::POINTER_ROOT) {
            self.connection
                .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)?
                .check()?;
        }
        Ok(())
    }

    /// Waits until the display has taken every event that was sent.
    ///
    /// The display drops events that it has not read when the tool ends.
    pub fn settle(&self) -> Result<(), Box<dyn Error>> {
        self.connection.get_input_focus()?.reply()?;
        Ok(())
    }

    /// Asks a window to close, like the close button of a window manager does.
    pub fn ask_to_close(&self, window: u32) -> Result<(), Box<dyn Error>> {
        let atom = |name: &[u8]| -> Result<u32, Box<dyn Error>> {
            Ok(self.connection.intern_atom(false, name)?.reply()?.atom)
        };
        let request = [atom(b"WM_DELETE_WINDOW")?, x11rb::CURRENT_TIME, 0, 0, 0];
        let message = ClientMessageEvent::new(32, window, atom(b"WM_PROTOCOLS")?, request);
        self.connection
            .send_event(false, window, EventMask::NO_EVENT, message)?
            .check()?;
        Ok(())
    }

    /// Turns the wheel by one step.
    pub fn turn_wheel(&self, up: bool) -> Result<(), Box<dyn Error>> {
        self.press_button(if up { WHEEL_UP } else { WHEEL_DOWN })
    }

    fn press_button(&self, button: u8) -> Result<(), Box<dyn Error>> {
        self.fake(BUTTON_PRESS_EVENT, button)?;
        self.fake(BUTTON_RELEASE_EVENT, button)?;
        Ok(self.connection.flush()?)
    }

    /// Presses and releases a shortcut.
    pub fn press(&self, shortcut: &Shortcut) -> Result<(), Box<dyn Error>> {
        let keycodes = shortcut
            .keysyms
            .iter()
            .map(|&keysym| self.keycode(keysym))
            .collect::<Result<Vec<_>, _>>()?;
        for &keycode in &keycodes {
            self.fake(KEY_PRESS_EVENT, keycode)?;
        }
        for &keycode in keycodes.iter().rev() {
            self.fake(KEY_RELEASE_EVENT, keycode)?;
        }
        Ok(self.connection.flush()?)
    }

    fn keycode(&self, keysym: u32) -> Result<u8, Box<dyn Error>> {
        let index = self
            .keysyms
            .chunks(self.keysyms_per_keycode)
            .position(|levels| levels.first() == Some(&keysym))
            .ok_or_else(|| format!("the keyboard has no key for keysym {keysym:#x}"))?;
        Ok(self.first_keycode + u8::try_from(index)?)
    }

    fn fake(&self, event: u8, detail: u8) -> Result<(), Box<dyn Error>> {
        self.connection
            .xtest_fake_input(event, detail, 0, self.root, 0, 0, 0)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_keeps_its_modifiers_before_the_key() {
        assert_eq!(
            "ctrl+shift+A".parse(),
            Ok(Shortcut {
                keysyms: vec![0xffe3, 0xffe1, u32::from('a')]
            })
        );
        assert_eq!(
            "ctrl+1".parse(),
            Ok(Shortcut {
                keysyms: vec![0xffe3, 0x31]
            })
        );
        assert!("ctrl+nothing".parse::<Shortcut>().is_err());
        assert!("".parse::<Shortcut>().is_err());
    }
}
