//! The D-Bus values and interfaces of an IBus engine.

use gio::glib::{ToVariant, Variant, VariantDict};

pub const SERVICE_NAME: &str = "org.freedesktop.IBus";
pub const SERVICE_PATH: &str = "/org/freedesktop/IBus";
pub const SERVICE_INTERFACE: &str = "org.freedesktop.IBus";
pub const FACTORY_PATH: &str = "/org/freedesktop/IBus/Factory";
pub const FACTORY_INTERFACE: &str = "org.freedesktop.IBus.Factory";
pub const ENGINE_INTERFACE: &str = "org.freedesktop.IBus.Engine";
pub const OBJECT_INTERFACE: &str = "org.freedesktop.IBus.Service";

/// Escape, as an X key symbol.
pub const KEY_ESCAPE: u32 = 0xff1b;
/// Set in the state of a key that goes up.
pub const RELEASED: u32 = 1 << 30;
/// Shift, Control, Alt, Super, Hyper, and Meta in the state of a key.
pub const MODIFIERS: u32 = 1 | 1 << 2 | 1 << 3 | 1 << 6 | 1 << 26 | 1 << 27 | 1 << 28;
/// `IBUS_INPUT_PURPOSE_PASSWORD`.
pub const PURPOSE_PASSWORD: u32 = 8;
/// `IBUS_INPUT_PURPOSE_PIN`.
pub const PURPOSE_PIN: u32 = 9;
/// The name of the context that has the focus when no text does.
pub const NO_CLIENT: &str = "fake";

const ATTRIBUTE_UNDERLINE: u32 = 1;
const UNDERLINE_SINGLE: u32 = 1;
/// The service commits the pending words when the text loses the focus.
const PREEDIT_COMMIT: u32 = 1;

/// The factory, the engine, and the life cycle interface the service calls.
pub const INTERFACES: &str = r#"
<node>
  <interface name="org.freedesktop.IBus.Factory">
    <method name="CreateEngine">
      <arg direction="in" type="s" name="name"/>
      <arg direction="out" type="o"/>
    </method>
  </interface>
  <interface name="org.freedesktop.IBus.Service">
    <method name="Destroy"/>
  </interface>
  <interface name="org.freedesktop.IBus.Engine">
    <method name="ProcessKeyEvent">
      <arg direction="in" type="u" name="keyval"/>
      <arg direction="in" type="u" name="keycode"/>
      <arg direction="in" type="u" name="state"/>
      <arg direction="out" type="b"/>
    </method>
    <method name="SetCursorLocation">
      <arg direction="in" type="i" name="x"/>
      <arg direction="in" type="i" name="y"/>
      <arg direction="in" type="i" name="w"/>
      <arg direction="in" type="i" name="h"/>
    </method>
    <method name="ProcessHandWritingEvent">
      <arg direction="in" type="ad" name="coordinates"/>
    </method>
    <method name="CancelHandWriting">
      <arg direction="in" type="u" name="n_strokes"/>
    </method>
    <method name="SetCapabilities">
      <arg direction="in" type="u" name="caps"/>
    </method>
    <method name="PropertyActivate">
      <arg direction="in" type="s" name="name"/>
      <arg direction="in" type="u" name="state"/>
    </method>
    <method name="PropertyShow">
      <arg direction="in" type="s" name="name"/>
    </method>
    <method name="PropertyHide">
      <arg direction="in" type="s" name="name"/>
    </method>
    <method name="CandidateClicked">
      <arg direction="in" type="u" name="index"/>
      <arg direction="in" type="u" name="button"/>
      <arg direction="in" type="u" name="state"/>
    </method>
    <method name="FocusIn"/>
    <method name="FocusInId">
      <arg direction="in" type="s" name="object_path"/>
      <arg direction="in" type="s" name="client"/>
    </method>
    <method name="FocusOut"/>
    <method name="FocusOutId">
      <arg direction="in" type="s" name="object_path"/>
    </method>
    <method name="Reset"/>
    <method name="Enable"/>
    <method name="Disable"/>
    <method name="PageUp"/>
    <method name="PageDown"/>
    <method name="CursorUp"/>
    <method name="CursorDown"/>
    <method name="SetSurroundingText">
      <arg direction="in" type="v" name="text"/>
      <arg direction="in" type="u" name="cursor_pos"/>
      <arg direction="in" type="u" name="anchor_pos"/>
    </method>
    <method name="PanelExtensionReceived">
      <arg direction="in" type="v" name="event"/>
    </method>
    <method name="PanelExtensionRegisterKeys">
      <arg direction="in" type="v" name="data"/>
    </method>
    <signal name="CommitText">
      <arg type="v" name="text"/>
    </signal>
    <signal name="UpdatePreeditText">
      <arg type="v" name="text"/>
      <arg type="u" name="cursor_pos"/>
      <arg type="b" name="visible"/>
      <arg type="u" name="mode"/>
    </signal>
    <signal name="UpdateAuxiliaryText">
      <arg type="v" name="text"/>
      <arg type="b" name="visible"/>
    </signal>
    <signal name="RequireSurroundingText"/>
    <property name="ContentType" type="(uu)" access="write"/>
    <property name="FocusId" type="b" access="read"/>
    <property name="ActiveSurroundingText" type="b" access="read"/>
  </interface>
</node>
"#;

fn attachments() -> Variant {
    VariantDict::new(None).end()
}

fn no_objects() -> Variant {
    Variant::array_from_iter::<Variant>([])
}

fn text_value(text: &str, attributes: Variant) -> Variant {
    Variant::tuple_from_iter([
        "IBusText".to_variant(),
        attachments(),
        text.to_variant(),
        Variant::from_variant(&Variant::tuple_from_iter([
            "IBusAttrList".to_variant(),
            attachments(),
            attributes,
        ])),
    ])
}

/// Counts the characters of `text` the way the service counts them.
pub fn length(text: &str) -> u32 {
    u32::try_from(text.chars().count()).unwrap_or(u32::MAX)
}

fn plain(text: &str) -> Variant {
    Variant::from_variant(&text_value(text, no_objects()))
}

fn underlined(text: &str) -> Variant {
    let attribute = Variant::tuple_from_iter([
        "IBusAttribute".to_variant(),
        attachments(),
        ATTRIBUTE_UNDERLINE.to_variant(),
        UNDERLINE_SINGLE.to_variant(),
        0_u32.to_variant(),
        length(text).to_variant(),
    ]);
    let attributes = Variant::array_from_iter::<Variant>([Variant::from_variant(&attribute)]);
    Variant::from_variant(&text_value(text, attributes))
}

/// The arguments of `CommitText`.
pub fn commit(text: &str) -> Variant {
    Variant::tuple_from_iter([plain(text)])
}

/// The arguments of `UpdatePreeditText`, which hide the pending words when `text` is empty.
pub fn preedit(text: &str) -> Variant {
    Variant::tuple_from_iter([
        if text.is_empty() {
            plain(text)
        } else {
            underlined(text)
        },
        length(text).to_variant(),
        (!text.is_empty()).to_variant(),
        PREEDIT_COMMIT.to_variant(),
    ])
}

/// The arguments of `UpdateAuxiliaryText`, which hide it when `text` is empty.
pub fn auxiliary(text: &str) -> Variant {
    Variant::tuple_from_iter([plain(text), (!text.is_empty()).to_variant()])
}

/// The arguments of `RegisterComponent` for a component with one engine, named `engine`.
pub fn component(engine: &str, label: &str) -> Variant {
    let version = env!("CARGO_PKG_VERSION");
    let description = Variant::tuple_from_iter(
        [
            "IBusEngineDesc".to_variant(),
            attachments(),
            engine.to_variant(),
            label.to_variant(),
            label.to_variant(),
        ]
        .into_iter()
        // Language, license, author, and icon.
        .chain(["", "AGPL-3.0", "Ganbaru", ""].map(|text| text.to_variant()))
        // The keyboard layout stays the one of the user.
        .chain(["default".to_variant(), 0_u32.to_variant()])
        // Hot keys, symbol, setup, layout variant and option, version, text domain, and property.
        .chain(std::iter::repeat_n("".to_variant(), 8)),
    );
    let engines = Variant::array_from_iter::<Variant>([Variant::from_variant(&description)]);
    let component = Variant::tuple_from_iter([
        "IBusComponent".to_variant(),
        attachments(),
        format!("{SERVICE_NAME}.{engine}").to_variant(),
        label.to_variant(),
        version.to_variant(),
        "AGPL-3.0".to_variant(),
        "Ganbaru".to_variant(),
        "".to_variant(),
        // The service never starts this component by itself.
        "".to_variant(),
        "".to_variant(),
        no_objects(),
        engines,
    ]);
    Variant::tuple_from_iter([Variant::from_variant(&component)])
}

/// The first own field of a serialized object of `kind`, which follows its name and attachments.
fn first_field(value: &Variant, kind: &str) -> Option<String> {
    let mut value = value.clone();
    while value.is::<Variant>() {
        value = value.as_variant()?;
    }
    if !value.is_container() || value.n_children() < 3 || value.child_value(0).str()? != kind {
        return None;
    }
    value.child_value(2).get()
}

/// The characters inside a serialized `IBusText`.
pub fn read_text(value: &Variant) -> Option<String> {
    first_field(value, "IBusText")
}

/// The name inside a serialized `IBusEngineDesc`.
pub fn read_engine_name(value: &Variant) -> Option<String> {
    first_field(value, "IBusEngineDesc").filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_has_the_shape_of_the_service() {
        assert_eq!(commit("hola").type_().as_str(), "(v)");
        assert_eq!(
            commit("hola").child_value(0).print(true),
            "<('IBusText', @a{sv} {}, 'hola', <('IBusAttrList', @a{sv} {}, @av [])>)>"
        );
    }

    #[test]
    fn pending_words_are_underlined_to_their_last_character() {
        let arguments = preedit("así");
        assert_eq!(arguments.type_().as_str(), "(vubu)");
        assert_eq!(
            arguments.print(true),
            "(<('IBusText', @a{sv} {}, 'así', <('IBusAttrList', @a{sv} {}, [<('IBusAttribute', @a{sv} {}, uint32 1, uint32 1, uint32 0, uint32 3)>])>)>, uint32 3, true, uint32 1)"
        );
        assert_eq!(preedit("").child_value(2), false.to_variant());
    }

    #[test]
    fn the_component_has_the_shape_of_the_service() {
        let arguments = component("ganbaru", "Ganbaru");
        assert_eq!(arguments.type_().as_str(), "(v)");
        let component = arguments.child_value(0).as_variant().expect("boxed");
        assert_eq!(component.type_().as_str(), "(sa{sv}ssssssssavav)");
        let engine = component
            .child_value(11)
            .child_value(0)
            .as_variant()
            .expect("boxed");
        assert_eq!(engine.type_().as_str(), "(sa{sv}ssssssssussssssss)");
        assert_eq!(read_engine_name(&engine).as_deref(), Some("ganbaru"));
    }

    #[test]
    fn text_and_engine_names_survive_a_round_trip_and_nothing_else_is_read() {
        assert_eq!(
            read_text(&commit("¿Qué?").child_value(0)).as_deref(),
            Some("¿Qué?")
        );
        for other in ["x".to_variant(), 1_u32.to_variant(), component("a", "b")] {
            assert_eq!(read_text(&other), None);
            assert_eq!(read_engine_name(&other), None);
        }
    }
}
