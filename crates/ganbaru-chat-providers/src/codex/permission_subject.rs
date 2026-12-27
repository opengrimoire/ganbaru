//! What a Codex permission request asks for, as an approval shows it.

use crate::event_values::bounded_subject;
use crate::events::{ApprovalSubject, ApprovalSubjectKind};
use serde_json::{Map, Value};

/// The line that stands for a part of a request that has no known text.
const UNREADABLE_PERMISSION: &str = "Other access that cannot be shown";

/// The lines of one permission request, and whether they state all of it.
struct PermissionLines {
    lines: Vec<String>,
    complete: bool,
}

impl PermissionLines {
    /// Adds a line once. Codex repeats an entry in its older lists.
    fn push(&mut self, line: String) {
        if !self.lines.contains(&line) {
            self.lines.push(line);
        }
    }

    fn unreadable(&mut self) {
        self.complete = false;
        self.push(UNREADABLE_PERMISSION.to_string());
    }

    /// Adds `access` for a described target, or records that the target has no known text.
    fn grant(&mut self, access: &str, target: Option<String>) {
        match target {
            Some(target) => self.push(format!("{access} {target}")),
            None => self.unreadable(),
        }
    }
}

/// The subject of an `item/permissions/requestApproval` request: one line per file entry and one
/// for network access, with the request's working directory as its location.
///
/// The subject is marked truncated when a part of the request is unknown or the text is cut.
pub(super) fn permission_subject(object: &Map<String, Value>) -> Option<ApprovalSubject> {
    let mut lines = PermissionLines {
        lines: Vec::new(),
        complete: true,
    };
    if let Some(permissions) = object.get("permissions") {
        describe_permissions(permissions, &mut lines);
    }
    if lines.lines.is_empty() {
        return None;
    }
    let (text, text_cut) = bounded_subject(&lines.lines.join("\n"));
    let location = object
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|cwd| !cwd.is_empty())
        .map(bounded_subject);
    let location_cut = location.as_ref().is_some_and(|(_, cut)| *cut);
    Some(ApprovalSubject {
        kind: ApprovalSubjectKind::Path,
        text,
        location: location.map(|(location, _)| location),
        truncated: text_cut || location_cut || !lines.complete,
    })
}

fn describe_permissions(permissions: &Value, lines: &mut PermissionLines) {
    let Some(permissions) = permissions.as_object() else {
        lines.unreadable();
        return;
    };
    for (name, value) in permissions {
        match (name.as_str(), value) {
            (_, Value::Null) => {}
            ("fileSystem", Value::Object(file_system)) => describe_file_system(file_system, lines),
            ("network", Value::Object(network)) => describe_network(network, lines),
            _ => lines.unreadable(),
        }
    }
}

fn describe_file_system(file_system: &Map<String, Value>, lines: &mut PermissionLines) {
    for (name, value) in file_system {
        match (name.as_str(), value) {
            (_, Value::Null) => {}
            ("entries", Value::Array(entries)) => {
                for entry in entries {
                    describe_entry(entry, lines);
                }
            }
            ("read", Value::Array(paths)) => describe_paths("Read", paths, lines),
            ("write", Value::Array(paths)) => describe_paths("Write", paths, lines),
            ("globScanMaxDepth", Value::Number(depth)) => {
                lines.push(format!("Patterns apply {depth} folders deep"));
            }
            _ => lines.unreadable(),
        }
    }
}

fn describe_paths(access: &str, paths: &[Value], lines: &mut PermissionLines) {
    for path in paths {
        lines.grant(access, shown_text(Some(path)));
    }
}

fn describe_entry(entry: &Value, lines: &mut PermissionLines) {
    let access = match entry.get("access").and_then(Value::as_str) {
        Some("read") => "Read",
        Some("write") => "Write",
        Some("deny") => "No access to",
        _ => {
            lines.unreadable();
            return;
        }
    };
    let target =
        entry
            .get("path")
            .and_then(|path| match path.get("type").and_then(Value::as_str)? {
                "path" => shown_text(path.get("path")),
                "glob_pattern" => shown_text(path.get("pattern"))
                    .map(|pattern| format!("files matching {pattern}")),
                "special" => special_location(path.get("value")?),
                _ => None,
            });
    lines.grant(access, target);
}

/// The name of a location that Codex describes instead of giving its path.
fn special_location(value: &Value) -> Option<String> {
    let name = match value.get("kind").and_then(Value::as_str)? {
        "root" => "the whole file system",
        "minimal" => "the basic system folders",
        "project_roots" => {
            return match value.get("subpath") {
                None | Some(Value::Null) => Some("the project folder".to_string()),
                subpath => {
                    shown_text(subpath).map(|subpath| format!("{subpath} in the project folder"))
                }
            };
        }
        "tmpdir" => "the temporary folder",
        "slash_tmp" => "/tmp",
        _ => return None,
    };
    Some(name.to_string())
}

/// A path or pattern on one line, with control characters written as escapes.
fn shown_text(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str().filter(|text| !text.is_empty())?;
    let mut shown = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_control() {
            shown.extend(character.escape_default());
        } else {
            shown.push(character);
        }
    }
    Some(shown)
}

fn describe_network(network: &Map<String, Value>, lines: &mut PermissionLines) {
    for (name, value) in network {
        match (name.as_str(), value) {
            (_, Value::Null) | ("enabled", Value::Bool(false)) => {}
            ("enabled", Value::Bool(true)) => lines.push("Network access".to_string()),
            _ => lines.unreadable(),
        }
    }
}
