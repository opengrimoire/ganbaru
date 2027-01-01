//! How the app looks: the theme, the font, the icons, and the sizes.

mod assets;
#[rustfmt::skip]
mod icons_generated;
pub mod metrics;

pub use assets::Assets;
pub use icons_generated::Icon;

use assets::icon_path;
use ganbaru_theme_tokens::{BUILT_IN_THEMES, Color, Theme, Tokens};
use gpui_kit::{App, Div, Global, Hsla, Rgba, Styled, Svg, WindowAppearance, div, px, rems, svg};

/// The theme that the app draws with now.
struct ActiveTheme(&'static Theme);

impl Global for ActiveTheme {}

/// Loads the font and sets the theme for the appearance of the system, or `chosen`.
///
/// # Errors
///
/// Fails when the font system refuses the included font.
pub fn install(chosen: Option<&'static Theme>, cx: &mut App) -> Result<(), String> {
    let theme = chosen.unwrap_or_else(|| theme_for(cx.window_appearance()));
    cx.set_global(ActiveTheme(theme));
    cx.text_system()
        .add_fonts(assets::fonts())
        .map_err(|error| format!("load the included font: {error}"))
}

/// The first built-in theme that is as light or dark as the system.
fn theme_for(appearance: WindowAppearance) -> &'static Theme {
    let is_dark = matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    BUILT_IN_THEMES
        .iter()
        .find(|theme| theme.is_dark == is_dark)
        .unwrap_or(&BUILT_IN_THEMES[0])
}

/// The element that fills a window, with the background, text color, and font of the app.
pub fn window_surface(cx: &App) -> Div {
    let tokens = tokens(cx);
    div()
        .size_full()
        .bg(tokens.background.hsla())
        .text_color(tokens.foreground.hsla())
        .font_family(metrics::FONT_FAMILY)
        .text_size(rems(1.))
}

/// The active theme.
pub fn theme(cx: &App) -> &'static Theme {
    cx.global::<ActiveTheme>().0
}

/// The color tokens of the active theme.
pub fn tokens(cx: &App) -> &'static Tokens {
    &theme(cx).tokens
}

/// Turns a color of the theme into a color of GPUI.
pub trait ToHsla {
    fn hsla(self) -> Hsla;
}

impl ToHsla for Color {
    fn hsla(self) -> Hsla {
        let [r, g, b, a] = self.channels().map(|channel| f32::from(channel) / 255.0);
        Rgba { r, g, b, a }.into()
    }
}

/// An icon with the usual line width, `size` pixels wide.
pub fn icon(icon: Icon, size: f32) -> Svg {
    icon_with_stroke(icon, size, metrics::ICON_STROKE)
}

/// An icon with another line width, in units of a 24 pixel icon.
pub fn icon_with_stroke(icon: Icon, size: f32, stroke: f32) -> Svg {
    svg()
        .path(icon_path(icon, stroke))
        .size(px(size))
        .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_appearance_of_the_system_picks_a_theme() {
        assert!(!theme_for(WindowAppearance::Light).is_dark);
        assert!(theme_for(WindowAppearance::VibrantDark).is_dark);
    }

    #[test]
    fn a_color_keeps_its_channels() {
        for color in [Color(0x17_17_1F_FF), Color(0x1E_88_E5_80), Color::WHITE] {
            let back = Rgba::from(color.hsla());
            let channels =
                [back.r, back.g, back.b, back.a].map(|channel| (channel * 255.0).round() as u8);
            assert_eq!(channels, color.channels());
        }
    }
}
