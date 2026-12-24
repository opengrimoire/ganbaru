//! Which provider families may start work that no person prompts at that moment.
//!
//! The rule lives here because builds without a provider runtime, such as Android, also schedule
//! messages and deliver them.

use crate::provider_names::provider_family_display_name;

/// Families whose vendor's terms do not clearly allow an unattended start.
///
/// Kiro's terms do not permit third-party automation harnesses.
const REFUSING_FAMILIES: [&str; 1] = ["kiro"];

/// Whether a scheduled message or a delegation may start work of `family_id`. A family this build
/// does not know may not.
#[must_use]
pub fn allows_unattended_starts(family_id: &str) -> bool {
    provider_family_display_name(family_id).is_some() && !REFUSING_FAMILIES.contains(&family_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_family_that_does_not_refuse_starts_unattended() {
        for allowed in ["codex", "claude", "github", "acp"] {
            assert!(allows_unattended_starts(allowed), "{allowed}");
        }
        for refused in ["kiro", "unknown", ""] {
            assert!(!allows_unattended_starts(refused), "{refused}");
        }
    }

    #[test]
    fn every_refusing_family_exists() {
        for family_id in REFUSING_FAMILIES {
            assert!(
                provider_family_display_name(family_id).is_some(),
                "{family_id}"
            );
        }
    }
}
