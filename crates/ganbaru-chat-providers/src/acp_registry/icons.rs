//! Checks the registry's icons before the interface draws them as images.
//!
//! A browser runs no script and loads no file from an SVG used as an image. The check adds a
//! small set of drawing elements, so an icon that needs anything else is left out.

use base64::Engine;

pub(super) const MAX_ICON_BYTES: usize = 32 * 1024;

const DRAWING_ELEMENTS: [&str; 18] = [
    "svg",
    "g",
    "path",
    "circle",
    "ellipse",
    "line",
    "polygon",
    "polyline",
    "rect",
    "text",
    "tspan",
    "title",
    "defs",
    "clipPath",
    "mask",
    "linearGradient",
    "radialGradient",
    "stop",
];

/// The SVG text of `bytes`, when it only draws shapes and refers to nothing outside itself.
pub(super) fn checked_icon(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_ICON_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?.trim();
    let text = match text.strip_prefix("<?xml") {
        Some(rest) => rest.split_once("?>")?.1.trim_start(),
        None => text,
    };
    let lowercase = text.to_ascii_lowercase();
    let refers_outside = ["href", "url(", "@import", "javascript:", "&"]
        .iter()
        .any(|reference| match *reference {
            // A fragment names a shape of the same document.
            "url(" => lowercase
                .match_indices("url(")
                .any(|(start, found)| !lowercase[start + found.len()..].starts_with('#')),
            other => lowercase.contains(other),
        });
    let draws_only = text.starts_with("<svg")
        && text.ends_with("</svg>")
        && text.split('<').skip(1).all(is_drawing_element);
    (draws_only && !refers_outside).then(|| text.to_string())
}

fn is_drawing_element(tag: &str) -> bool {
    let name = tag.strip_prefix('/').unwrap_or(tag);
    let name = name
        .split(|character: char| character.is_ascii_whitespace() || matches!(character, '>' | '/'))
        .next()
        .unwrap_or_default();
    DRAWING_ELEMENTS.contains(&name)
}

/// `icon` as an address the interface can draw.
pub(super) fn icon_data_url(icon: &str) -> String {
    format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(icon)
    )
}
