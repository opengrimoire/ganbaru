//! A window that draws one rectangle after each key and each wheel step, to check the probe itself.

use std::error::Error;
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    ChangeGCAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, InputFocus,
    Rectangle, WindowClass,
};

const SIZE: u16 = 600;

fn main() -> Result<(), Box<dyn Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let window = connection.generate_id()?;
    let events = EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::EXPOSURE;
    connection.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        SIZE,
        SIZE,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().event_mask(events),
    )?;
    connection.map_window(window)?;
    let context = connection.generate_id()?;
    connection.create_gc(context, window, &CreateGCAux::new())?;
    connection.flush()?;
    let mut color = 0x0020_4060_u32;
    loop {
        let event = connection.wait_for_event()?;
        if matches!(event, Event::Expose(_)) {
            connection.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)?;
        }
        if matches!(
            event,
            Event::Expose(_) | Event::KeyPress(_) | Event::ButtonPress(_)
        ) {
            color = color.rotate_left(3) & 0x00ff_ffff;
            connection.change_gc(context, &ChangeGCAux::new().foreground(color))?;
            let area = Rectangle {
                x: 0,
                y: 0,
                width: SIZE,
                height: SIZE,
            };
            connection.poly_fill_rectangle(window, context, &[area])?;
            connection.flush()?;
        }
    }
}
