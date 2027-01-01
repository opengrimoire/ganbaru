use crate::{BUILT_IN_THEMES, Color, EventColors, PALETTE_SIZE, Theme};
use serde::Deserialize;
use std::collections::BTreeMap;

const THEMES: &str = include_str!("../../../fixtures/themes.json");
const COLOR_MATH: &str = include_str!("../../../fixtures/color-math.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ThemeFixture {
    id: String,
    tokens: BTreeMap<String, String>,
    events: Vec<EventFixture>,
    without_color: ColorsFixture,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EventFixture {
    slot: usize,
    full: ColorsFixture,
    past: ColorsFixture,
    outside_month: ColorsFixture,
    status_badge: ColorsFixture,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColorsFixture {
    #[serde(alias = "bg")]
    background: String,
    #[serde(alias = "foreground")]
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MathFixture {
    background: String,
    ink: String,
    blend: String,
    contrast: f64,
    foreground: String,
}

/// Reads `#RRGGBB` or `#RRGGBBAA`.
fn color(hex: &str) -> Color {
    let digits = hex.strip_prefix('#').expect("a color starts with #");
    let value = u32::from_str_radix(digits, 16).expect("a color has hex digits");
    match digits.len() {
        6 => Color(value << 8 | 0xFF),
        8 => Color(value),
        other => panic!("{hex} has {other} digits"),
    }
}

impl ColorsFixture {
    fn colors(&self) -> EventColors {
        EventColors {
            background: color(&self.background),
            text: color(&self.text),
        }
    }
}

#[test]
fn every_built_in_theme_has_the_tokens_of_the_styles() {
    let fixtures: Vec<ThemeFixture> = serde_json::from_str(THEMES).expect("read the themes");
    assert_eq!(fixtures.len(), BUILT_IN_THEMES.len());
    for fixture in fixtures {
        let theme = Theme::by_id(&fixture.id).expect("a built-in theme");
        let expected: BTreeMap<_, _> = fixture
            .tokens
            .iter()
            .map(|(name, hex)| (name.as_str(), color(hex)))
            .collect();
        assert_eq!(BTreeMap::from(theme.tokens.entries()), expected);
    }
}

#[test]
fn every_slot_has_the_colors_of_the_calendar_and_the_projects() {
    let fixtures: Vec<ThemeFixture> = serde_json::from_str(THEMES).expect("read the themes");
    for fixture in fixtures {
        let theme = Theme::by_id(&fixture.id).expect("a built-in theme");
        assert_eq!(fixture.events.len(), PALETTE_SIZE);
        for event in fixture.events {
            let slot = Some(event.slot);
            let place = format!("{} slot {}", fixture.id, event.slot);
            assert_eq!(theme.event(slot), event.full.colors(), "{place}");
            assert_eq!(theme.past_event(slot), event.past.colors(), "{place}");
            assert_eq!(
                theme.outside_month_event(slot),
                event.outside_month.colors(),
                "{place}"
            );
            assert_eq!(
                theme.status_badge(slot),
                event.status_badge.colors(),
                "{place}"
            );
        }
        let fallback = fixture.without_color.colors();
        assert_eq!(theme.event(None), fallback);
        assert_eq!(theme.event(Some(PALETTE_SIZE)), fallback);
    }
}

#[test]
fn the_color_math_gives_the_results_of_the_current_app() {
    let fixtures: Vec<MathFixture> = serde_json::from_str(COLOR_MATH).expect("read the color math");
    assert!(!fixtures.is_empty());
    for fixture in fixtures {
        let (background, ink) = (color(&fixture.background), color(&fixture.ink));
        let place = format!("{ink:?} on {background:?}");
        assert_eq!(ink.mix(background, 0.35), color(&fixture.blend), "{place}");
        assert!(
            (background.contrast(ink) - fixture.contrast).abs() < 1e-9,
            "{place}"
        );
        assert_eq!(
            background.readable_foreground(ink, color("#888888"), 4.5),
            color(&fixture.foreground),
            "{place}"
        );
    }
}

#[test]
fn an_opacity_replaces_only_the_last_channel() {
    assert_eq!(Color(0x1234_56FF).with_opacity(0.5), Color(0x1234_5680));
    assert_eq!(Color(0x1234_5600).with_opacity(2.0), Color(0x1234_56FF));
}
