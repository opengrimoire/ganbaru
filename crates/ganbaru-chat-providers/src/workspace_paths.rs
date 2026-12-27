//! Where a path that a provider asks to use lies.

use ganbaru_chat_contracts::protected_paths::path_is_protected;
use std::path::{Component, Path, PathBuf};

/// Reports whether a requested path resolves inside the workspace and names
/// neither repository metadata nor credentials, so an edit to it may be
/// approved without asking.
pub(crate) fn path_is_in_workspace(value: &str, workspace: &Path) -> bool {
    let path = Path::new(value);
    // A `..` is refused in absolute paths too: the walk below stops at the first part that
    // exists, and a program that resolves the rest by text would leave the workspace.
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return false;
    }
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace.join(path)
    };
    let mut existing = candidate.as_path();
    // A link whose target is missing counts as existing, so that it is not mistaken for a new file.
    while std::fs::symlink_metadata(existing).is_err() {
        let Some(parent) = existing.parent() else {
            return false;
        };
        existing = parent;
    }
    let Ok(canonical) = std::fs::canonicalize(existing) else {
        return false;
    };
    let (Ok(resolved), Ok(missing)) = (
        canonical.strip_prefix(workspace),
        candidate.strip_prefix(existing),
    ) else {
        return false;
    };
    !path_is_protected(&slash_path(&resolved.join(missing)))
        && candidate
            .strip_prefix(workspace)
            .map_or(true, |requested| !path_is_protected(&slash_path(requested)))
}

/// Joins normal path components with `/`, the separator that path patterns use.
pub(crate) fn slash_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether `raw` names a path under `root` whose components below the root are all plain,
/// visible names. An absolute path outside the root as written, a climbing component, or a
/// name that starts with a dot does not count, and neither does a path through an existing
/// symbolic link, which could lead the edit outside the root.
pub(crate) fn ordinary_path_under(root: &Path, raw: &str) -> bool {
    let path = Path::new(raw);
    let relative = if path.is_absolute() {
        match path.strip_prefix(root) {
            Ok(relative) => relative,
            Err(_) => return false,
        }
    } else {
        path
    };
    let mut names = 0usize;
    for component in relative.components() {
        match component {
            Component::Normal(name) if !name.to_string_lossy().starts_with('.') => {
                names += 1;
            }
            Component::CurDir => {}
            _ => return false,
        }
    }
    names > 0 && !passes_a_symlink(root, relative)
}

/// Whether any existing component of `relative` below `root` is a symbolic link. A component
/// that cannot be inspected counts as one, and the walk stops at the first missing component.
fn passes_a_symlink(root: &Path, relative: &Path) -> bool {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            continue;
        };
        current.push(name);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => return true,
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return false,
            Err(_) => return true,
        }
    }
    false
}

/// Whether a Glob pattern stays under `root`: it never climbs with `..` or starts from the
/// home directory, and an absolute pattern starts with the root.
pub(crate) fn pattern_stays_inside(root: &Path, pattern: &str) -> bool {
    let pattern = Path::new(pattern);
    !pattern.as_os_str().is_empty()
        && !pattern.to_string_lossy().starts_with('~')
        && !pattern
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        && (pattern.is_relative() || pattern.starts_with(root))
}

/// Whether `raw` resolves inside `root`. A relative path resolves against the root, and the
/// nearest existing ancestor is canonicalized so symbolic links and parent components cannot
/// lead out. A missing component that climbs, or a path the CLI would expand from the home
/// directory, counts as outside.
pub(crate) fn inside_root(root: &Path, raw: &str) -> bool {
    if raw.is_empty() || raw.starts_with('~') || raw.contains('\0') {
        return false;
    }
    let candidate = root.join(raw);
    let mut existing = candidate.as_path();
    loop {
        if let Ok(canonical) = std::fs::canonicalize(existing) {
            return canonical.starts_with(root);
        }
        // A missing final component that is not a plain name, such as `..`, has no file
        // name, so the walk stops there and the path counts as outside.
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(_)) => existing = parent,
            _ => return false,
        }
    }
}

/// The path that `raw` resolves to when it lies inside `root`, with the missing part of a new
/// file kept as written, or none when it lies outside or cannot be resolved.
///
/// A link whose target is missing cannot be resolved, because a write through it would create the
/// target wherever that is.
pub(crate) fn resolve_inside(root: &Path, raw: &str) -> Option<PathBuf> {
    if !inside_root(root, raw) {
        return None;
    }
    let candidate = root.join(raw);
    let mut existing = candidate.as_path();
    while std::fs::symlink_metadata(existing).is_err() {
        existing = existing.parent()?;
    }
    let canonical = std::fs::canonicalize(existing).ok()?;
    let missing = candidate.strip_prefix(existing).ok()?;
    canonical.starts_with(root).then(|| {
        missing
            .components()
            .fold(canonical, |path, component| path.join(component))
    })
}

/// `path` with `.` and `..` components applied as text, without reading the disk.
pub(crate) fn normalize_as_text(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    normalized
}

/// The part of the absolute `path` below `root` as written, or none when no parent of `path` is
/// the root.
///
/// Parents are compared after they are resolved, because a program can write the root in another
/// form, such as a Windows path without the verbatim prefix. The outermost match counts, so a link
/// inside the root that leads back to it stays part of the result.
pub(crate) fn written_below_root(root: &Path, path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .filter(|parent| std::fs::canonicalize(parent).is_ok_and(|resolved| resolved == root))
        .last()
        .and_then(|parent| path.strip_prefix(parent).ok())
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::tests::support::TestDirectory;

    #[test]
    fn new_and_existing_files_of_the_workspace_are_inside() {
        let directory = TestDirectory::new("workspace-paths");
        let workspace = std::fs::canonicalize(directory.path()).unwrap();
        std::fs::write(workspace.join("note.txt"), "").unwrap();
        assert!(path_is_in_workspace("note.txt", &workspace));
        assert!(path_is_in_workspace("new/folder/file.txt", &workspace));
        assert!(!path_is_in_workspace("../note.txt", &workspace));
        let escape = format!("{}/missing/../../../outside.txt", workspace.display());
        assert!(!path_is_in_workspace(&escape, &workspace));
        let inside = format!("{}/new/file.txt", workspace.display());
        assert!(path_is_in_workspace(&inside, &workspace));
        assert!(!path_is_in_workspace(".git/config", &workspace));
    }

    #[test]
    fn a_resolved_path_keeps_the_missing_part_and_stays_inside() {
        let directory = TestDirectory::new("resolved-paths");
        let root = std::fs::canonicalize(directory.path()).unwrap();
        std::fs::write(root.join("note.txt"), "").unwrap();
        assert_eq!(
            resolve_inside(&root, "note.txt"),
            Some(root.join("note.txt"))
        );
        assert_eq!(resolve_inside(&root, "."), Some(root.clone()));
        assert_eq!(
            resolve_inside(&root, "new/file.txt"),
            Some(root.join("new/file.txt"))
        );
        assert_eq!(resolve_inside(&root, "../note.txt"), None);
        assert_eq!(
            normalize_as_text(&root.join("a/./b/../note.txt")),
            root.join("a/note.txt")
        );
        assert_eq!(
            written_below_root(&root, &root.join("new/file.txt")),
            Some(PathBuf::from("new/file.txt"))
        );
        assert_eq!(written_below_root(&root, root.parent().unwrap()), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_workspace_is_outside_even_without_its_target() {
        let directory = TestDirectory::new("workspace-links");
        let workspace = std::fs::canonicalize(directory.path()).unwrap();
        let outside = workspace.parent().unwrap().join("ganbaru-missing-target");
        std::os::unix::fs::symlink(&outside, workspace.join("missing")).unwrap();
        std::os::unix::fs::symlink(workspace.parent().unwrap(), workspace.join("up")).unwrap();
        assert!(!path_is_in_workspace("missing", &workspace));
        assert!(!path_is_in_workspace("up/new.txt", &workspace));
    }
}
