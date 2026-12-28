//! The writes every host calls: each checks what the local person may change in the spaces the
//! rows live in, then commits.
//!
//! The pool must come from a connection that ensured the identity of the local person. The write
//! functions of the other modules check nothing, so only code that holds an answer of
//! [`crate::guard`] calls them. Groups, view preferences, custom emojis, and event links live in
//! personal rows that no space shares, so their writes have no entry here.

pub mod fields;
pub mod projects;
pub mod relationships;
pub mod structure;
pub mod tasks;
pub mod views;

#[cfg(test)]
mod tests {
    /// The sources of the guarded writes, with how many each has, so a scan that finds none fails.
    const SOURCES: [(&str, &str, usize); 6] = [
        ("fields", include_str!("guarded/fields.rs"), 7),
        ("projects", include_str!("guarded/projects.rs"), 4),
        ("relationships", include_str!("guarded/relationships.rs"), 6),
        ("structure", include_str!("guarded/structure.rs"), 12),
        ("tasks", include_str!("guarded/tasks.rs"), 8),
        ("views", include_str!("guarded/views.rs"), 4),
    ];

    #[test]
    fn every_write_checks_the_guard_before_it_reaches_the_vault() {
        for (file, source, count) in SOURCES {
            let functions: Vec<&str> = source.split("\npub async fn ").skip(1).collect();
            assert_eq!(functions.len(), count, "{file}");
            for function in functions {
                let name = function.split('(').next().unwrap_or_default();
                let body = function.split("\n}\n").next().unwrap_or(function);
                let checked = body
                    .find("guard::require")
                    .unwrap_or_else(|| panic!("{file}: {name} runs no guard"));
                let first_await = body.find(".await").unwrap_or_default();
                assert!(
                    checked < first_await,
                    "{file}: {name} reaches the vault before its guard"
                );
            }
        }
    }
}
