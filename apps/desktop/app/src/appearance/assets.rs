//! The font and the icons, which are part of the program file.

use super::icons_generated::{ICONS, Icon};
use gpui_kit::{AssetSource, SharedString};
use std::borrow::Cow;

const ICON_FOLDER: &str = "icons";

/// Serves the icons. The path names the line width, because GPUI paints an icon from its file.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        Ok(load_icon(path).map(|svg| Cow::Owned(svg.into_bytes())))
    }

    fn list(&self, _path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// The font files, which GPUI keeps for the life of the app.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![Cow::Borrowed(include_bytes!(
        "../../assets/fonts/InterVariable.ttf"
    ))]
}

pub fn icon_path(icon: Icon, stroke: f32) -> SharedString {
    let (_, name, _) = ICONS[icon as usize];
    format!("{ICON_FOLDER}/{stroke}/{name}.svg").into()
}

fn load_icon(path: &str) -> Option<String> {
    let (stroke, name) = path
        .strip_prefix(ICON_FOLDER)?
        .strip_prefix('/')?
        .strip_suffix(".svg")?
        .split_once('/')?;
    let stroke: f32 = stroke.parse().ok()?;
    let (_, _, shapes) = ICONS.iter().find(|(_, known, _)| *known == name)?;
    Some(format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' \
         fill='none' stroke='black' stroke-width='{stroke}' stroke-linecap='round' \
         stroke-linejoin='round'>{shapes}</svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_a_file_at_its_path() {
        for (index, (icon, name, shapes)) in ICONS.into_iter().enumerate() {
            assert_eq!(icon as usize, index);
            let svg = load_icon(&icon_path(icon, 1.5)).expect(name);
            assert!(svg.contains("stroke-width='1.5'"));
            assert!(svg.contains(shapes));
        }
    }

    #[test]
    fn an_unknown_path_has_no_file() {
        for path in [
            "",
            "icons",
            "icons/1.6/no-such-icon.svg",
            "icons/x/house.svg",
        ] {
            assert!(load_icon(path).is_none(), "{path}");
        }
    }
}
