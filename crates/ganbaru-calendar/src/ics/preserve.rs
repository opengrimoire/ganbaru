//! Preserved source components, which keep what the event projection cannot hold for export.

use crate::import::{
    CalendarImportPreservation, CalendarImportPreservedComponent, CalendarImportPreservedObject,
};

use super::component::{Component, Property};
use super::import_payload::{ImportIds, clamp_sequence};
use super::jcal::component_jcal;
use super::number::whole_number;
use super::project::STANDARD_PROPERTIES;

/// Preserves every calendar with its own properties and component tree.
pub(super) fn preserve(
    calendars: &[Component],
    text: &str,
    diagnostics: &[String],
    source_name: &str,
    source_kind: &str,
    ids: &mut ImportIds,
) -> CalendarImportPreservation {
    let diagnostics = serde_json::json!(diagnostics).to_string();
    CalendarImportPreservation {
        source_kind: source_kind.to_string(),
        source_name: source_name.to_string(),
        source_fingerprint: source_fingerprint(text),
        objects: calendars
            .iter()
            .map(|calendar| CalendarImportPreservedObject {
                id: ids.next(),
                prodid: calendar.text("prodid"),
                version: calendar.text("version"),
                method: calendar.text("method"),
                calendar_scale: calendar.text("calscale"),
                raw_jcal: component_jcal(calendar),
                diagnostics: diagnostics.clone(),
                components: preserve_all(&calendar.components, ids),
            })
            .collect(),
    }
}

/// Recursion is bounded by the nesting limit of the reader.
fn preserve_all(
    components: &[Component],
    ids: &mut ImportIds,
) -> Vec<CalendarImportPreservedComponent> {
    components
        .iter()
        .map(|component| CalendarImportPreservedComponent {
            id: ids.next(),
            component_type: component.name.clone(),
            uid: component.text("uid"),
            recurrence_id: component.text("recurrence-id"),
            recurrence_id_value_type: component
                .first("recurrence-id")
                .map(|property| property.value_type.clone()),
            sequence: component
                .text("sequence")
                .and_then(|value| whole_number(&value))
                .map(clamp_sequence),
            dtstart_key: component.text("dtstart"),
            raw_jcal: component_jcal(component),
            preservation_status: match component.name.as_str() {
                "vevent" | "valarm" | "vtimezone" => "partial",
                _ => "unsupported",
            }
            .to_string(),
            projection_warnings: serde_json::json!(projection_warnings(component)).to_string(),
            components: preserve_all(&component.components, ids),
        })
        .collect()
}

/// Names the parts of a component that Calendar keeps but does not show.
fn projection_warnings(component: &Component) -> Vec<String> {
    let is_projected: fn(&str) -> bool = match component.name.as_str() {
        "vevent" => is_projected_event_property,
        "valarm" => |name| matches!(name, "action" | "trigger" | "description"),
        "vtimezone" => {
            return vec![
                "VTIMEZONE is preserved for export while the app projection uses a resolved timezone identifier."
                    .to_string(),
            ];
        }
        name => {
            return vec![format!(
                "{} is preserved without a Ganbaru projection.",
                name.to_uppercase()
            )];
        }
    };
    let kind = component.name.to_uppercase();
    let mut warnings = Vec::new();
    let mut reported = std::collections::HashSet::new();
    let mut push = |warning: String| {
        if reported.insert(warning.clone()) {
            warnings.push(warning);
        }
    };
    for property in &component.properties {
        let name = property.name.to_uppercase();
        if !is_projected(&property.name) {
            let extended = component.name == "vevent" && property.name.starts_with("x-");
            push(if extended {
                format!("{kind} property {name} is preserved as an extended property only.")
            } else {
                format!("{kind} property {name} is preserved but not projected.")
            });
        }
        for param in unprojected_params(property) {
            push(format!(
                "{kind} property {name} parameter {} is preserved but not projected.",
                param.to_uppercase()
            ));
        }
    }
    warnings
}

fn is_projected_event_property(name: &str) -> bool {
    STANDARD_PROPERTIES.contains(&name)
        || matches!(
            name,
            "x-google-guest-can-modify"
                | "x-google-guest-can-invite-others"
                | "x-google-guest-can-see-other-guests"
        )
}

fn unprojected_params(property: &Property) -> impl Iterator<Item = &str> {
    let projected: &[&str] = match property.name.as_str() {
        "attendee" => &["cn", "role", "partstat", "rsvp"],
        "organizer" => &["cn"],
        "dtstart" | "dtend" | "exdate" | "rdate" => &["tzid", "value"],
        "recurrence-id" => &["tzid", "value", "range"],
        _ => &[],
    };
    property
        .params
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(move |name| !projected.contains(name))
}

/// A 32-bit FNV-1a hash of the source text, which tells whether a file changed since its import.
fn source_fingerprint(text: &str) -> String {
    let hash = text.chars().fold(0x811c_9dc5_u32, |hash, c| {
        (hash ^ u32::from(c)).wrapping_mul(0x0100_0193)
    });
    format!("{hash:08x}")
}
