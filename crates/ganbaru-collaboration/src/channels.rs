//! The people a private channel or direct conversation of a shared project admits.
//!
//! Both are restricted child spaces of the project's space: only the people their own list
//! names receive their rows. The creator founds the space and holds it as its owner, so the
//! list names everyone else. Each listed person must be an active member of the project, and is
//! admitted with no more than they hold there: talking needs the comment capability, so a
//! project member who can only view is admitted to view.

use std::collections::BTreeSet;
use std::fmt;

use ganbaru_contacts::PersonPublicKey;
use ganbaru_sync_contracts::Capabilities;

use crate::{Member, MemberStatus};

/// The most people a private channel lists besides its creator.
pub const MAX_PRIVATE_CHANNEL_MEMBERS: usize = 64;

/// What a private conversation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateConversationKind {
    /// A named channel with its chosen members.
    Channel,
    /// A conversation between the creator and exactly one other person.
    Direct,
}

/// A person a private conversation admits, with the access the admission grants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateAdmission {
    /// The admitted person.
    pub person: PersonPublicKey,
    /// What the person may do in the conversation.
    pub capabilities: Capabilities,
    /// When the access ends, the end of the person's project access, `None` when it does not.
    pub expires_at_ms: Option<i64>,
}

/// Why the people picked for a private conversation are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateMembersError {
    /// A private channel lists more people than [`MAX_PRIVATE_CHANNEL_MEMBERS`].
    TooMany,
    /// A direct conversation is with exactly one other person.
    NotOnePerson,
    /// A picked person is not an active member of the project.
    NotProjectMember,
}

impl fmt::Display for PrivateMembersError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooMany => write!(
                formatter,
                "a private channel lists at most {MAX_PRIVATE_CHANNEL_MEMBERS} people"
            ),
            Self::NotOnePerson => {
                formatter.write_str("a direct conversation is with exactly one other person")
            }
            Self::NotProjectMember => {
                formatter.write_str("a picked person is not an active member of the project")
            }
        }
    }
}

impl std::error::Error for PrivateMembersError {}

/// The admissions for `picks`, made by `creator` among the members of the project's space
/// `project`. Repeated picks count once and a pick of the creator is dropped. A private channel
/// may list nobody else yet; a direct conversation needs exactly one other person.
///
/// # Errors
///
/// Returns [`PrivateMembersError`] when the picks break a rule above or name a person who is
/// not an active project member.
pub fn plan_private_members(
    kind: PrivateConversationKind,
    creator: &PersonPublicKey,
    picks: &[PersonPublicKey],
    project: &[Member],
) -> Result<Vec<PrivateAdmission>, PrivateMembersError> {
    let mut seen = BTreeSet::new();
    let others: Vec<&PersonPublicKey> = picks
        .iter()
        .filter(|person| *person != creator)
        .filter(|person| seen.insert(**person))
        .collect();
    match kind {
        PrivateConversationKind::Channel if others.len() > MAX_PRIVATE_CHANNEL_MEMBERS => {
            return Err(PrivateMembersError::TooMany);
        }
        PrivateConversationKind::Direct if others.len() != 1 => {
            return Err(PrivateMembersError::NotOnePerson);
        }
        PrivateConversationKind::Channel | PrivateConversationKind::Direct => {}
    }
    others
        .into_iter()
        .map(|person| {
            let member = project
                .iter()
                .find(|member| member.person == *person && member.status == MemberStatus::Active)
                .ok_or(PrivateMembersError::NotProjectMember)?;
            let capabilities = if member.capabilities.grants(Capabilities::COMMENT) {
                Capabilities::COMMENT
            } else {
                Capabilities::NONE
            };
            Ok(PrivateAdmission {
                person: *person,
                capabilities,
                expires_at_ms: member.access_end_ms,
            })
        })
        .collect()
}
